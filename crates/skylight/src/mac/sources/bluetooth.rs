//! Looks at the paired devices now and then, to tell when one connects or
//! leaves.

use super::{Battery, Device, Kind, Level, Maker, Told, SETTLE};
use crate::sources::{post, Event};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::collections::HashMap;
use std::time::{Duration, Instant};

type Object = Retained<AnyObject>;

#[link(name = "IOBluetooth", kind = "framework")]
unsafe extern "C" {}

/// macOS ends a program that asks about Bluetooth without saying why in the
/// Info.plist of its bundle, so without that nothing is asked. A terminal that
/// starts the program is asked for its own reason, so only a start by the
/// system counts: from Finder, `open` or at login.
fn may_ask() -> bool {
    if std::os::unix::process::parent_id() != 1 {
        return false;
    }
    unsafe {
        let bundle: Object = msg_send![class!(NSBundle), mainBundle];
        let key = NSString::from_str("NSBluetoothAlwaysUsageDescription");
        let why: Option<Object> = msg_send![&*bundle, objectForInfoDictionaryKey: &*key];
        why.is_some()
    }
}

fn answers(object: &AnyObject, what: Sel) -> bool {
    let yes: Bool = unsafe { msg_send![object, respondsToSelector: what] };
    yes.as_bool()
}

/// A number of a device, which macOS only tells through calls of its own.
fn number<T: objc2::encode::EncodeReturn>(device: &AnyObject, what: Sel) -> Option<T> {
    answers(device, what).then(|| unsafe { objc2::runtime::MessageReceiver::send_message(device, what, ()) })
}

/// The levels of headsets. 0 is one that is not known.
fn battery(device: &AnyObject) -> Battery {
    let level = |what| {
        let percent = number::<u8>(device, what).filter(|p| (1..=100).contains(p))?;
        Some(Level { percent, charging: false })
    };
    let (left, right, case) =
        (level(sel!(batteryPercentLeft)), level(sel!(batteryPercentRight)), level(sel!(batteryPercentCase)));
    let whole = if left.or(right).is_some() { None } else { level(sel!(batteryPercentCombined)).or_else(|| level(sel!(batteryPercentSingle))) };
    Battery { left, right, case, whole }
}

fn maker(device: &AnyObject) -> Maker {
    Some((number(device, sel!(vendorID))?, number(device, sel!(productID))?)).filter(|m| m.0 != 0)
}

/// Each connected device by its address.
type Connected = HashMap<String, Device>;

fn connected() -> Connected {
    let mut found = HashMap::new();
    let Some(class) = AnyClass::get(c"IOBluetoothDevice") else { return found };
    unsafe {
        let all: Option<Object> = msg_send![class, pairedDevices];
        let Some(all) = all else { return found };
        let count: usize = msg_send![&*all, count];
        for i in 0..count {
            let device: Object = msg_send![&*all, objectAtIndex: i];
            let on: Bool = msg_send![&*device, isConnected];
            if !on.as_bool() {
                continue;
            }
            let address: Option<Retained<NSString>> = msg_send![&*device, addressString];
            let name: Option<Retained<NSString>> = msg_send![&*device, name];
            let (Some(address), Some(name)) = (address, name) else { continue };
            let (major, minor): (u32, u32) =
                (msg_send![&*device, deviceClassMajor], msg_send![&*device, deviceClassMinor]);
            let name = name.to_string();
            let kind = Kind::classic(major as i32, minor as i32).named(&name);
            let battery = battery(&device);
            found.insert(address.to_string(), Device { battery, ..Device::new(name, kind, maker(&device), true) });
        }
    }
    found
}

pub fn start() {
    if !may_ask() {
        return;
    }
    crate::sources::work("bluetooth", || {
        let mut told = Told::default();
        let mut known: Option<Connected> = None;
        loop {
            let now = objc2::rc::autoreleasepool(|_| connected());
            now.values().for_each(super::here);
            // What is connected at the start is no news.
            if let Some(before) = &known {
                for (address, device) in &now {
                    if before.contains_key(address) || !told.news(&device.name, device.kind, true, Instant::now()) {
                        continue;
                    }
                    post(Event::Device(device.clone()));
                    if !device.battery.any() {
                        std::thread::sleep(SETTLE);
                        let later = objc2::rc::autoreleasepool(|_| connected());
                        if let Some(later) = later.get(address).filter(|d| d.battery.any()) {
                            post(Event::Device(later.clone()));
                        }
                    }
                }
                for (address, device) in before {
                    if now.contains_key(address) {
                        continue;
                    }
                    let gone = Device { on: false, battery: Battery::default(), ..device.clone() };
                    super::here(&gone);
                    if told.news(&device.name, device.kind, false, Instant::now()) {
                        post(Event::Device(gone));
                    }
                }
            }
            known = Some(now);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}
