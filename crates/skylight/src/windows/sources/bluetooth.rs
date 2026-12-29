//! Windows keeps the list of devices, classic and low energy.

use super::{charged, Battery, Device, Kind, Maker, Told, SETTLE};
use crate::sources::{apple, fastpair, post, Event};
use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, SOCKADDR_BTH};
use windows::Win32::Networking::WinSock::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const CONTAINER: &str = "System.Devices.Aep.ContainerId";
/// Battery level the system keeps for a device, in percent.
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
/// How long to listen for what a pair tells everyone, and how long the closest
/// one has to stay the closest.
const LISTEN: Duration = Duration::from_secs(8);
const SURE: Duration = Duration::from_millis(900);

#[derive(Default)]
struct Shared {
    /// Watchers that listed what was already connected.
    ready: [bool; 2],
    known: HashMap<String, (Device, Option<GUID>)>,
    told: Told,
    /// When the levels were last read again.
    read: Option<Instant>,
}

static SHARED: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
/// Reading keeps the radio busy for a moment, and batteries take their time.
const APART: Duration = Duration::from_secs(120);

/// Reads the levels of what is worn again, for someone who looks at them now.
pub fn again() {
    let Some(shared) = SHARED.get() else { return };
    let mut s = shared.lock().unwrap();
    if s.read.is_some_and(|r| r.elapsed() < APART) {
        return;
    }
    let mut worn: Vec<_> = s.known.iter().filter(|(_, d)| d.0.kind.worn()).map(|(id, d)| (HSTRING::from(id.as_str()), d.clone())).collect();
    worn.dedup_by(|a, b| a.1 .0.name == b.1 .0.name);
    if worn.is_empty() {
        return;
    }
    s.read = Some(Instant::now());
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        for (id, (device, container)) in worn {
            let modern = id.to_string_lossy().contains("BluetoothLE");
            if let Some(battery) = parts(&device, &id, modern).or_else(|| level(&container?).ok().map(Battery::of)) {
                charged(&device.name, battery);
            }
        }
    });
}

pub fn start() {
    crate::sources::work("bluetooth", || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let shared = SHARED.get_or_init(Arc::default);
        // They work for as long as they are kept.
        let _watchers = [watch(false, shared), watch(true, shared)];
        loop {
            std::thread::park();
        }
    });
}

fn watch(modern: bool, shared: &Arc<Mutex<Shared>>) -> Result<DeviceWatcher> {
    let on = BluetoothConnectionStatus::Connected;
    let which = if modern {
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(on)?
    } else {
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(on)?
    };
    let watcher = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&which, &wanted(CONTAINER))?;
    let mine = shared.clone();
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, info| {
        let info = info.ok()?;
        let (id, name) = (info.Id()?, info.Name()?.to_string_lossy());
        if name.is_empty() {
            return Ok(());
        }
        let kind = kind(&id, modern).unwrap_or(Kind::Other).named(&name);
        let container = container(info);
        let maker = container.as_ref().ok().and_then(|c| maker(c).ok().flatten());
        let device = Device::new(name, kind, maker, true);
        super::here(&device);
        let news = {
            let mut s = mine.lock().unwrap();
            s.known.insert(id.to_string_lossy(), (device.clone(), container.as_ref().ok().copied()));
            s.ready[modern as usize] && s.told.news(&device.name, device.kind, true, Instant::now())
        };
        if news {
            post(Event::Device(device.clone()));
        }
        if news || device.kind.worn() {
            // Not here, or the next device would have to wait.
            std::thread::spawn(move || {
                unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                let battery = parts(&device, &id, modern).or_else(|| {
                    std::thread::sleep(SETTLE);
                    level(&container.ok()?).ok().map(Battery::of)
                });
                if let Some(battery) = battery {
                    charged(&device.name, battery);
                    if news {
                        post(Event::Device(Device { battery, ..device }));
                    }
                }
            });
        }
        Ok(())
    }))?;
    let mine = shared.clone();
    watcher.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, gone| {
        let id = gone.ok()?.Id()?.to_string_lossy();
        let mut s = mine.lock().unwrap();
        if let Some((device, _)) = s.known.remove(&id) {
            // The other half of the same device may still be connected.
            let half = s.known.values().any(|k| k.0.name == device.name);
            if !half {
                super::here(&Device { on: false, ..device.clone() });
            }
            if !half && s.told.news(&device.name, device.kind, false, Instant::now()) {
                post(Event::Device(Device { on: false, ..device }));
            }
        }
        Ok(())
    }))?;
    let mine = shared.clone();
    watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
        mine.lock().unwrap().ready[modern as usize] = true;
        Ok(())
    }))?;
    watcher.Start()?;
    Ok(watcher)
}

fn wanted(what: &str) -> windows::Foundation::Collections::IIterable<HSTRING> {
    vec![HSTRING::from(what)].into()
}

fn kind(id: &HSTRING, modern: bool) -> Result<Kind> {
    if modern {
        let look = BluetoothLEDevice::FromIdAsync(id)?.join()?.Appearance()?;
        return Ok(Kind::modern(look.Category()?, look.SubCategory()?));
    }
    let class = BluetoothDevice::FromIdAsync(id)?.join()?.ClassOfDevice()?;
    Ok(Kind::classic(class.MajorClass()?.0, class.MinorClass()?.0))
}

/// What all entries of one physical device have in common.
fn container(info: &DeviceInformation) -> Result<GUID> {
    info.Properties()?.Lookup(&CONTAINER.into())?.cast::<IPropertyValue>()?.GetGuid()
}

fn entries(container: &GUID) -> Result<DeviceInformationCollection> {
    let which = format!("System.Devices.ContainerId:=\"{{{container:?}}}\"");
    DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &which.into(), &wanted(BATTERY), DeviceInformationKind::Device,
    )?
    .join()
}

/// The numbers of the maker and the model are in the names of the entries.
fn maker(container: &GUID) -> Result<Maker> {
    for entry in &entries(container)? {
        if let Some(numbers) = numbers(&entry.Id()?.to_string_lossy()) {
            return Ok(Some(numbers));
        }
    }
    Ok(None)
}

fn numbers(id: &str) -> Maker {
    let id = id.to_uppercase();
    let hex = |from: &str| {
        let rest = &id[id.find(from)? + from.len()..];
        let end = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
        // In front of the maker is which list its number is from.
        u16::from_str_radix(rest.get(end.checked_sub(4)?..end)?, 16).ok()
    };
    Some((hex("VID&")?, hex("PID&")?))
}

/// The level belongs to another entry of the same physical device.
fn level(container: &GUID) -> Result<u8> {
    for entry in &entries(container)? {
        let level = entry.Properties()?.Lookup(&BATTERY.into()).and_then(|v| v.cast::<IPropertyValue>()?.GetUInt8());
        if let Ok(level) = level {
            return Ok(level.min(100));
        }
    }
    Err(windows::Win32::Foundation::E_FAIL.into())
}

/// The levels of each side and the case, from devices that have them.
fn parts(device: &Device, id: &HSTRING, modern: bool) -> Option<Battery> {
    if let Some(model) = device.apple() {
        return overheard(model).ok()?;
    }
    if modern || device.kind != Kind::Earbuds {
        return None;
    }
    let address = BluetoothDevice::FromIdAsync(id).ok()?.join().ok()?.BluetoothAddress().ok()?;
    asked(address)
}

/// What the closest pair of this model tells everyone. Listens for a moment
/// only, as it keeps the radio busy.
fn overheard(model: u16) -> Result<Option<Battery>> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    let only = BluetoothLEManufacturerData::new()?;
    only.SetCompanyId(apple::MAKER)?;
    watcher.AdvertisementFilter()?.Advertisement()?.ManufacturerData()?.Append(&only)?;
    let (send, get) = channel();
    watcher.Received(&TypedEventHandler::<BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementReceivedEventArgs>::new(move |_, heard| {
        let heard = heard.ok()?;
        for data in &heard.Advertisement()?.GetManufacturerDataByCompanyId(apple::MAKER)? {
            let data = data.Data()?;
            let mut bytes = vec![0; data.Length()? as usize];
            DataReader::FromBuffer(&data)?.ReadBytes(&mut bytes)?;
            if let Some((whose, battery)) = apple::heard(&bytes) {
                if whose == model {
                    let _ = send.send((heard.BluetoothAddress()?, heard.RawSignalStrengthInDBm()?, battery));
                }
            }
        }
        Ok(())
    }))?;
    watcher.Start()?;
    let (end, mut first, mut nearby) = (Instant::now() + LISTEN, None, apple::Nearby::default());
    loop {
        let until = first.map_or(end, |f: Instant| end.min(f + SURE));
        match get.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok((from, strength, battery)) => {
                nearby.hear(from, strength, battery);
                first.get_or_insert_with(Instant::now);
            }
            Err(_) => break,
        }
    }
    watcher.Stop()?;
    Ok(nearby.closest())
}

/// What earbuds say on the channel of Fast Pair. Those without it refuse. It is
/// closed at once, as they talk to one program at a time.
fn asked(address: u64) -> Option<Battery> {
    struct Line(SOCKET);
    impl Drop for Line {
        fn drop(&mut self) {
            unsafe {
                closesocket(self.0);
                WSACleanup();
            }
        }
    }
    unsafe {
        if WSAStartup(0x0202, &mut WSADATA::default()) != 0 {
            return None;
        }
        let line = match socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32) {
            Ok(s) => Line(s),
            Err(_) => {
                WSACleanup();
                return None;
            }
        };
        let wait = 3000u32.to_ne_bytes();
        setsockopt(line.0, SOL_SOCKET, SO_RCVTIMEO, Some(&wait));
        let to = SOCKADDR_BTH { addressFamily: AF_BTH, btAddr: address, serviceClassId: GUID::from_u128(fastpair::CHANNEL), port: 0 };
        if connect(line.0, (&raw const to).cast(), size_of::<SOCKADDR_BTH>() as i32) != 0 {
            return None;
        }
        let (mut all, mut some, end) = (vec![], [0u8; 256], Instant::now() + Duration::from_secs(4));
        while Instant::now() < end && all.len() < 4096 {
            let count = recv(line.0, &mut some, SEND_RECV_FLAGS(0));
            if count <= 0 {
                break;
            }
            all.extend_from_slice(&some[..count as usize]);
            if let Some(battery) = fastpair::told(&all) {
                return Some(battery);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_maker_is_in_the_name_of_an_entry() {
        assert_eq!(numbers(r"BTHENUM\{0000110B-0000-1000-8000-00805F9B34FB}_VID&0001004C_PID&2024\7&1"), Some((0x004C, 0x2024)));
        assert_eq!(numbers(r"BTHLEDEVICE\{0000180F}_DEV_VID&02046D_PID&B012_REV&0007"), Some((0x046D, 0xB012)));
        assert_eq!(numbers(r"BTHENUM\DEV_001122334455\7&169"), None);
        assert_eq!(numbers("VID&1_PID&2"), None);
    }
}
