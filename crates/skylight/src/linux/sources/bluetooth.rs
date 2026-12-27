//! BlueZ keeps the list of devices and tells when one connects or leaves.

use super::{Battery, Device, Kind, Maker, Told, SETTLE};
use crate::sources::{apple, bus, fastpair, post, Event};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.bluez";
const DEVICE: &str = "org.bluez.Device1";
/// How long a device may take to answer.
const PATIENCE: Duration = Duration::from_secs(4);

pub fn start() {
    crate::sources::work("bluetooth", || {
        let Some(bus) = bus::system() else { return };
        // Listening comes first, so nothing is missed in between.
        let Some(news) = bus::changes(&bus, "/org/bluez") else { return };
        let mut known: HashMap<String, Device> = HashMap::new();
        let mut told = Told::default();
        for (path, interface, new) in news {
            let Some(on) = new.get("Connected").filter(|_| interface == DEVICE).and_then(bus::yes) else { continue };
            // One that leaves for good may be gone from the list already.
            let Some(device) = look(&bus, &path).or_else(|| known.get(&path).cloned()) else { continue };
            let device = Device { on, ..device };
            known.insert(path.clone(), device.clone());
            super::here(&device);
            if !told.news(&device.name, device.kind, on, Instant::now()) {
                continue;
            }
            post(Event::Device(device.clone()));
            if on {
                let bus = bus.clone();
                // Not here, or the next device would have to wait.
                std::thread::spawn(move || {
                    let battery = parts(&bus, &path, &device).or_else(|| {
                        std::thread::sleep(SETTLE);
                        level(&bus, &path)
                    });
                    if let Some(battery) = battery {
                        post(Event::Device(Device { battery, ..device }));
                    }
                });
            }
        }
    });
}

fn look(bus: &Connection, path: &str) -> Option<Device> {
    let device = bus::proxy(bus, SERVICE, path, DEVICE)?;
    let name: String = device.get_property("Alias").ok()?;
    let class = device.get_property::<u32>("Class").ok().map(|c| Kind::classic((c >> 8 & 0x1f) as i32, (c >> 2 & 0x3f) as i32));
    let look = || device.get_property::<u16>("Appearance").ok().map(|a| Kind::modern(a >> 6, a & 0x3f));
    let kind = class.filter(|k| *k != Kind::Other).or_else(look).unwrap_or(Kind::Other).named(&name);
    let maker = device.get_property::<String>("Modalias").ok().and_then(|m| maker(&m));
    (!name.is_empty()).then(|| Device::new(name, kind, maker, true))
}

/// From a text such as `bluetooth:v004Cp2024d0A10`.
fn maker(alias: &str) -> Maker {
    let numbers = alias.split_once(":v")?.1;
    let hex = |part: Option<&str>| u16::from_str_radix(part?, 16).ok();
    (numbers.get(4..5)? == "p").then_some((hex(numbers.get(..4))?, hex(numbers.get(5..9))?))
}

fn level(bus: &Connection, path: &str) -> Option<Battery> {
    let level: u8 = bus::proxy(bus, SERVICE, path, "org.bluez.Battery1")?.get_property("Percentage").ok()?;
    Some(Battery::of(level))
}

/// The levels of each side and the case, from devices that have them.
fn parts(bus: &Connection, path: &str, device: &Device) -> Option<Battery> {
    if device.apple().is_some() {
        let address: String = bus::proxy(bus, SERVICE, path, DEVICE)?.get_property("Address").ok()?;
        return told_by_apple(numbers(&address)?);
    }
    (device.kind == Kind::Earbuds).then(|| asked(bus, path))?
}

/// The numbers of an address, the last one first, as the system wants them.
fn numbers(address: &str) -> Option<[u8; 6]> {
    let all: Vec<u8> = address.split(':').rev().map_while(|n| u8::from_str_radix(n, 16).ok()).collect();
    all.try_into().ok()
}

/// An address on Bluetooth's plain channels, which `libc` does not have.
#[repr(C)]
struct Place {
    family: libc::sa_family_t,
    channel: u16,
    address: [u8; 6],
    fixed: u16,
    kind: u8,
}

/// Apple's earbuds say all of their levels to the percent on a channel of their
/// own. It is closed at once, as they talk to one program at a time.
fn told_by_apple(address: [u8; 6]) -> Option<Battery> {
    const CHANNEL: u16 = 0x1001;
    let socket = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
    if socket < 0 {
        return None;
    }
    let line = unsafe { OwnedFd::from_raw_fd(socket) };
    patient(&line);
    let to = Place { family: libc::AF_BLUETOOTH as _, channel: CHANNEL.to_le(), address, fixed: 0, kind: 0 };
    if unsafe { libc::connect(socket, (&raw const to).cast(), size_of::<Place>() as _) } != 0 {
        return None;
    }
    let mut line = File::from(line);
    for hello in apple::HELLO {
        line.write_all(hello).ok()?;
        std::thread::sleep(Duration::from_millis(200));
    }
    let (mut some, end) = ([0; 1024], Instant::now() + PATIENCE);
    while Instant::now() < end {
        // Each read is one message.
        let count = line.read(&mut some).ok().filter(|n| *n > 0)?;
        if let Some(battery) = apple::told(&some[..count]) {
            return Some(battery);
        }
    }
    None
}

/// Neither connecting nor waiting for an answer takes forever.
fn patient(line: &impl AsRawFd) {
    let wait = libc::timeval { tv_sec: PATIENCE.as_secs() as _, tv_usec: 0 };
    for what in [libc::SO_RCVTIMEO, libc::SO_SNDTIMEO] {
        unsafe { libc::setsockopt(line.as_raw_fd(), libc::SOL_SOCKET, what, (&raw const wait).cast(), size_of::<libc::timeval>() as _) };
    }
}

/// BlueZ opens the channel of Fast Pair and hands it over to this.
struct Profile(Sender<zbus::zvariant::OwnedFd>);

#[zbus::interface(name = "org.bluez.Profile1")]
impl Profile {
    fn new_connection(&self, _device: OwnedObjectPath, line: zbus::zvariant::OwnedFd, _more: HashMap<String, OwnedValue>) {
        let _ = self.0.send(line);
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) {}

    fn release(&self) {}
}

/// What earbuds say on the channel of Fast Pair. Those without it refuse.
fn asked(bus: &Connection, path: &str) -> Option<Battery> {
    let id = uuid(fastpair::CHANNEL);
    let device = bus::proxy(bus, SERVICE, path, DEVICE)?;
    if !device.get_property::<Vec<String>>("UUIDs").ok()?.iter().any(|u| u.eq_ignore_ascii_case(&id)) {
        return None;
    }
    let own = ObjectPath::try_from("/io/github/coppsary/Skylight/FastPair").ok()?;
    let manager = bus::proxy(bus, SERVICE, "/org/bluez", "org.bluez.ProfileManager1")?;
    let (send, get) = channel();
    if !bus.object_server().at(&own, Profile(send)).ok()? {
        // Another pair is being asked right now.
        return None;
    }
    let options = HashMap::from([("Role", Value::from("client")), ("AutoConnect", Value::from(false))]);
    let battery = manager.call::<_, _, ()>("RegisterProfile", &(&own, &id, options)).ok().and_then(|_| {
        // The answer to the call may be late, but the line comes anyway.
        let _ = device.call::<_, _, ()>("ConnectProfile", &(&id,));
        let line = get.recv_timeout(PATIENCE).ok()?;
        let battery = read(File::from(OwnedFd::from(line)));
        let _ = device.call::<_, _, ()>("DisconnectProfile", &(&id,));
        battery
    });
    let _ = manager.call::<_, _, ()>("UnregisterProfile", &(&own,));
    let _ = bus.object_server().remove::<Profile, _>(&own);
    battery
}

fn read(mut line: File) -> Option<Battery> {
    // BlueZ's lines do not wait by themselves.
    unsafe {
        let how = libc::fcntl(line.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(line.as_raw_fd(), libc::F_SETFL, how & !libc::O_NONBLOCK);
    }
    patient(&line);
    let (mut all, mut some, end) = (vec![], [0; 256], Instant::now() + PATIENCE);
    while Instant::now() < end && all.len() < 4096 {
        let count = line.read(&mut some).ok().filter(|n| *n > 0)?;
        all.extend_from_slice(&some[..count]);
        if let Some(battery) = fastpair::told(&all) {
            return Some(battery);
        }
    }
    None
}

fn uuid(number: u128) -> String {
    let n = format!("{number:032x}");
    format!("{}-{}-{}-{}-{}", &n[..8], &n[8..12], &n[12..16], &n[16..20], &n[20..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maker_address_and_channel_are_read_as_bluez_writes_them() {
        assert_eq!(maker("bluetooth:v004Cp2024d0A10"), Some((0x004C, 0x2024)));
        assert_eq!(maker("usb:v054Cp0CE6d0100"), Some((0x054C, 0x0CE6)));
        assert_eq!((maker(""), maker("bluetooth:v00"), maker("bluetooth:v004Cx2024")), (None, None, None));
        assert_eq!(numbers("00:11:22:33:44:FF"), Some([0xFF, 0x44, 0x33, 0x22, 0x11, 0]));
        assert_eq!(numbers("00:11"), None);
        assert_eq!(uuid(fastpair::CHANNEL), "df21fe2c-2515-4fdb-8886-f12c4d67927c");
        assert_eq!((size_of::<Place>(), std::mem::offset_of!(Place, address)), (14, 4));
    }

    #[test]
    fn levels_come_in_over_a_line_in_pieces() {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut theirs = theirs;
        theirs.write_all(&[3, 1, 0, 1, 9, 3, 3]).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            theirs.write_all(&[0, 3, 80, 81, 0x7F]).unwrap();
        });
        let b = read(File::from(OwnedFd::from(ours))).unwrap();
        assert_eq!((b.left.unwrap().percent, b.right.unwrap().percent, b.case), (80, 81, None));
    }
}
