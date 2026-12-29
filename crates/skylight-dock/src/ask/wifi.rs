//! Wireless networks. It only joins those that Windows already knows, so no password
//! ever comes by here.

use serde_json::{json, Value};
use windows::core::{Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::WiFi::*;

pub struct Wifi {
    handle: HANDLE,
    id: GUID,
}

fn check(code: u32) -> Result<()> {
    WIN32_ERROR(code).ok()
}

/// A name in the text of the network itself.
fn name(s: &DOT11_SSID) -> String {
    String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).trim_matches('\0').to_string()
}

fn wide(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

impl Wifi {
    pub fn open() -> Option<Self> {
        unsafe {
            let (mut version, mut handle) = (0, HANDLE::default());
            check(WlanOpenHandle(2, None, &mut version, &mut handle)).ok()?;
            let mut all = std::ptr::null_mut();
            let id = check(WlanEnumInterfaces(handle, None, &mut all)).ok().and_then(|_| {
                let first = ((*all).dwNumberOfItems > 0).then(|| (*all).InterfaceInfo[0].InterfaceGuid);
                WlanFreeMemory(all.cast());
                first
            });
            if id.is_none() {
                WlanCloseHandle(handle, None);
            }
            Some(Self { handle, id: id? })
        }
    }

    /// The network that is in use.
    pub fn name(&self) -> Option<String> {
        unsafe {
            let (mut size, mut now) = (0, std::ptr::null_mut());
            check(WlanQueryInterface(self.handle, &self.id, wlan_intf_opcode_current_connection, None, &mut size, &mut now, None)).ok()?;
            let about = &*now.cast::<WLAN_CONNECTION_ATTRIBUTES>();
            let name = (about.isState == wlan_interface_state_connected).then(|| name(&about.wlanAssociationAttributes.dot11Ssid));
            WlanFreeMemory(now);
            name.filter(|n| !n.is_empty())
        }
    }

    /// Looks around anew, which takes some seconds. The list grows meanwhile.
    pub fn scan(&self) {
        unsafe { WlanScan(self.handle, &self.id, None, None, None) };
    }

    /// Those that are near, the one in use first, then known ones, then strong ones.
    pub fn nets(&self) -> Result<Vec<Value>> {
        let mut all = vec![];
        unsafe {
            let mut list = std::ptr::null_mut();
            check(WlanGetAvailableNetworkList(self.handle, &self.id, 0, None, &mut list))?;
            let found = std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
            for n in found {
                let has = |flag: u32| n.dwFlags & flag != 0;
                all.push(Net {
                    name: name(&n.dot11Ssid), profile: wide(&n.strProfileName), strong: n.wlanSignalQuality.min(100),
                    lock: n.bSecurityEnabled.as_bool(), on: has(WLAN_AVAILABLE_NETWORK_CONNECTED),
                });
            }
            WlanFreeMemory(list.cast());
        }
        Ok(tidy(all).into_iter().map(|n| json!({
            "name": n.name, "profile": n.profile, "strong": n.strong, "lock": n.lock, "on": n.on,
        })).collect())
    }

    /// Joins one that Windows knows, by the name it is kept under.
    pub fn join(&self, profile: &str) -> Result<()> {
        let profile = HSTRING::from(profile);
        let how = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile.as_ptr()),
            dot11BssType: dot11_BSS_type_any,
            ..Default::default()
        };
        check(unsafe { WlanConnect(self.handle, &self.id, &how, None) })
    }
}

impl Drop for Wifi {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Net {
    name: String,
    /// Empty for one that Windows does not know.
    profile: String,
    strong: u32,
    lock: bool,
    on: bool,
}

/// Windows lists a known one twice, and hidden ones without a name.
fn tidy(mut all: Vec<Net>) -> Vec<Net> {
    all.retain(|n| !n.name.is_empty());
    all.sort_by(|a, b| (b.on, !b.profile.is_empty(), b.strong).cmp(&(a.on, !a.profile.is_empty(), a.strong)));
    let mut out: Vec<Net> = vec![];
    for n in all {
        if !out.iter().any(|o| o.name == n.name) {
            out.push(n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_in_order_and_each_is_there_once() {
        let n = |name: &str, profile: &str, strong, on| Net { name: name.into(), profile: profile.into(), strong, on, lock: true };
        let all = tidy(vec![n("Cafe", "", 90, false), n("", "", 99, false), n("Home", "", 70, false), n("Work", "Work", 20, false), n("Home", "Home", 70, true)]);
        let names: Vec<_> = all.iter().map(|n| (n.name.as_str(), n.on)).collect();
        assert_eq!(names, [("Home", true), ("Work", false), ("Cafe", false)]);
        assert_eq!(all[0].profile, "Home");
    }
}
