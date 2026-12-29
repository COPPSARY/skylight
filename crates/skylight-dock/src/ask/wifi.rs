//! Wireless networks. A password for a new one goes straight to Windows, which keeps it.
//! It is never written down or told to anyone else.

use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::core::{Result, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, E_FAIL, HANDLE, WIN32_ERROR};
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
        Ok(self.near()?.into_iter().map(|n| json!({
            "name": n.name, "profile": n.profile, "strong": n.strong, "lock": n.lock, "on": n.on, "asks": n.safe.asks(),
        })).collect())
    }

    fn near(&self) -> Result<Vec<Net>> {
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
                    id: n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)].to_vec(),
                    safe: Safe::of(n.bSecurityEnabled.as_bool(), n.dot11DefaultAuthAlgorithm, n.dot11DefaultCipherAlgorithm),
                });
            }
            WlanFreeMemory(list.cast());
        }
        Ok(tidy(all))
    }

    /// Joins a network and waits until that worked or not. `profile` is what Windows keeps
    /// it under, or empty for a new one. If it does not work, all is as it was before.
    pub fn join(&self, net: &str, profile: &str, key: Option<&str>) -> std::result::Result<(), No> {
        let mine = JOINS.fetch_add(1, Relaxed) + 1;
        let before = self.profile();
        let (name, undo) = if profile.is_empty() || key.is_some() { self.learn(net, profile, key).map_err(|_| No::Other)? } else { (profile.to_string(), Undo::Nothing) };
        let done = self.go(&name);
        if done.is_err() {
            let _ = match undo {
                Undo::Nothing => Ok(()),
                Undo::Forget => check(unsafe { WlanDeleteProfile(self.handle, &self.id, &HSTRING::from(&name), None) }),
                Undo::Put(old, flags) => self.keep(&old, flags, true),
            };
            // Unless the user has picked another one meanwhile.
            if let Some(b) = before.filter(|b| *b != name && JOINS.load(Relaxed) == mine && self.name().is_none()) {
                let _ = self.connect(&b);
            }
        }
        done
    }

    /// Lets Windows know a network, or its new password. Says what it is kept under.
    fn learn(&self, net: &str, profile: &str, key: Option<&str>) -> Result<(String, Undo)> {
        let about = self.near()?.into_iter().find(|n| n.name == net).ok_or(E_FAIL)?;
        if !profile.is_empty() {
            let (old, flags) = self.kept(profile).ok_or(E_FAIL)?;
            self.keep(&about.describe(profile, key).ok_or(E_FAIL)?, flags, true)?;
            return Ok((profile.into(), Undo::Put(old, flags)));
        }
        // One of that name can be there for a network that was secured in another way.
        let name = (1..10).map(|i| if i == 1 { net.to_string() } else { format!("{net} {i}") }).find(|n| self.kept(n).is_none()).ok_or(E_FAIL)?;
        let text = about.describe(&name, key).ok_or(E_FAIL)?;
        self.keep(&text, 0, false).or_else(|e| {
            // Not everyone may add one for all users.
            if e.code() == ERROR_ACCESS_DENIED.to_hresult() { self.keep(&text, WLAN_PROFILE_USER, false) } else { Err(e) }
        })?;
        Ok((name, Undo::Forget))
    }

    fn keep(&self, text: &str, flags: u32, over: bool) -> Result<()> {
        let mut why = 0;
        check(unsafe { WlanSetProfile(self.handle, &self.id, flags, &HSTRING::from(text), PCWSTR::null(), over, None, &mut why) })
    }

    /// How Windows describes one that it knows. The password in it stays scrambled.
    fn kept(&self, profile: &str) -> Option<(String, u32)> {
        unsafe {
            let (mut text, mut flags) = (PWSTR::null(), 0);
            check(WlanGetProfile(self.handle, &self.id, &HSTRING::from(profile), None, &mut text, Some(&mut flags), None)).ok()?;
            let own = text.to_string().ok();
            WlanFreeMemory(text.0.cast());
            Some((own?, flags & (WLAN_PROFILE_USER | WLAN_PROFILE_GROUP_POLICY)))
        }
    }

    /// What the network in use is kept under.
    fn profile(&self) -> Option<String> {
        self.near().ok()?.into_iter().find(|n| n.on).map(|n| n.profile).filter(|p| !p.is_empty())
    }

    fn go(&self, profile: &str) -> std::result::Result<(), No> {
        let (tell, news) = channel::<Step>();
        let hear = |on: Option<&Sender<Step>>| unsafe {
            let (from, to) = on.map_or((WLAN_NOTIFICATION_SOURCE_NONE, None), |t| (WLAN_NOTIFICATION_SOURCE_ACM, Some(std::ptr::from_ref(t).cast())));
            check(WlanRegisterNotification(self.handle, from, false, on.and(Some(heard as _)), to, None, None))
        };
        let begun = hear(Some(&tell)).and_then(|_| self.connect(profile));
        let mut end = Instant::now() + MOST;
        let mut done = Err(No::Other);
        while begun.is_ok() {
            let Ok(step) = news.recv_timeout(end.saturating_duration_since(Instant::now())) else { break };
            match step.says(profile) {
                Some(Said::Ends(how)) => {
                    // The end does not always repeat why an attempt failed.
                    done = how.map_err(|no| if done == Err(No::Key) { No::Key } else { no });
                    break;
                }
                Some(Said::Failed(no)) => {
                    // Windows may try once more, but not for ever.
                    done = Err(no);
                    end = end.min(Instant::now() + RETRY);
                }
                None => {}
            }
        }
        // This waits for one that is told right now, so nobody uses `tell` after it.
        let _ = hear(None);
        done
    }

    fn connect(&self, profile: &str) -> Result<()> {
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

const MOST: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(8);

/// Counts them, so that an older one does not disturb what came after it.
static JOINS: AtomicU32 = AtomicU32::new(0);

/// Why a network was not joined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum No {
    /// The password is not the right one, as far as Windows can tell.
    Key,
    Other,
}

impl No {
    fn of(reason: u32) -> Self {
        let from = WLAN_REASON_CODE_MSMSEC_CONNECT_BASE;
        if (from..WLAN_REASON_CODE_MSMSEC_BASE + WLAN_REASON_CODE_RANGE_SIZE).contains(&reason) { No::Key } else { No::Other }
    }
}

/// How to make Windows forget what it was just told.
enum Undo {
    Nothing,
    Forget,
    Put(String, u32),
}

/// How a network is secured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Safe {
    Open,
    /// Encrypted, but without a password.
    Owe,
    /// With a password, by what Windows calls that and the encryption.
    Key(&'static str, &'static str),
    /// Such as with a name for each user, which Windows has to ask for.
    #[default]
    More,
}

impl Safe {
    fn of(lock: bool, how: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Self {
        let code = match cipher {
            DOT11_CIPHER_ALGO_CCMP => Some("AES"),
            DOT11_CIPHER_ALGO_TKIP => Some("TKIP"),
            _ => None,
        };
        match (how, code) {
            (DOT11_AUTH_ALGO_OWE, _) => Safe::Owe,
            (DOT11_AUTH_ALGO_80211_OPEN, _) if !lock => Safe::Open,
            (DOT11_AUTH_ALGO_WPA3_SAE, Some(c)) => Safe::Key("WPA3SAE", c),
            (DOT11_AUTH_ALGO_RSNA_PSK, Some(c)) => Safe::Key("WPA2PSK", c),
            (DOT11_AUTH_ALGO_WPA_PSK, Some(c)) => Safe::Key("WPAPSK", c),
            _ => Safe::More,
        }
    }

    fn asks(self) -> &'static str {
        match self { Safe::Open | Safe::Owe => "", Safe::Key(..) => "key", Safe::More => "more" }
    }
}

/// Whether it can be a password of a wireless network at all.
pub fn fits(key: &str) -> bool {
    (8..=63).contains(&key.len()) && key.bytes().all(|b| (0x20..0x7f).contains(&b)) || raw(key)
}

/// The key itself, as 64 digits.
fn raw(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).fold(String::new(), |mut all, c| {
        match c {
            '&' => all += "&amp;",
            '<' => all += "&lt;",
            '>' => all += "&gt;",
            '"' => all += "&quot;",
            '\'' => all += "&apos;",
            c => all.push(c),
        }
        all
    })
}

/// Something that Windows told while it connects.
struct Step {
    code: u32,
    profile: String,
    reason: u32,
}

#[derive(Debug, PartialEq)]
enum Said {
    Ends(std::result::Result<(), No>),
    /// One attempt failed.
    Failed(No),
}

impl Step {
    fn says(&self, wanted: &str) -> Option<Said> {
        if self.profile != wanted {
            return None;
        }
        match self.code {
            c if c == wlan_notification_acm_connection_complete.0 as u32 => Some(Said::Ends(if self.reason == WLAN_REASON_CODE_SUCCESS { Ok(()) } else { Err(No::of(self.reason)) })),
            c if c == wlan_notification_acm_connection_attempt_fail.0 as u32 => Some(Said::Failed(No::of(self.reason))),
            _ => None,
        }
    }
}

unsafe extern "system" fn heard(what: *mut L2_NOTIFICATION_DATA, to: *mut core::ffi::c_void) {
    unsafe {
        let (Some(what), Some(to)) = (what.as_ref(), to.cast::<Sender<Step>>().as_ref()) else { return };
        let ours = [wlan_notification_acm_connection_complete.0 as u32, wlan_notification_acm_connection_attempt_fail.0 as u32].contains(&what.NotificationCode);
        if !ours || what.pData.is_null() || (what.dwDataSize as usize) < std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, dwFlags) {
            return;
        }
        let about = what.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
        let (name, reason) = ((&raw const (*about).strProfileName).read_unaligned(), (&raw const (*about).wlanReasonCode).read_unaligned());
        let _ = to.send(Step { code: what.NotificationCode, profile: wide(&name), reason });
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
    /// Its name as it is sent out, which need not be text.
    id: Vec<u8>,
    safe: Safe,
}

impl Net {
    /// As Windows wants to be told. None for one that needs more than a password.
    fn describe(&self, profile: &str, key: Option<&str>) -> Option<String> {
        let (how, code, key) = match (self.safe, key) {
            (Safe::Open, _) => ("open", "none", None),
            (Safe::Owe, _) => ("OWE", "AES", None),
            (Safe::Key(how, code), Some(key)) if fits(key) => (how, code, Some(key)),
            _ => return None,
        };
        // Many take both the new way and the one before it.
        let both = if (how, code) == ("WPA3SAE", "AES") { r#"<transitionMode xmlns="http://www.microsoft.com/networking/WLAN/profile/v4">true</transitionMode>"# } else { "" };
        let key = key.map(|k| {
            let kind = if raw(k) { "networkKey" } else { "passPhrase" };
            format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", plain(k))
        }).unwrap_or_default();
        // It does not go back by itself to one that anybody could pretend to be.
        let mode = if self.safe == Safe::Open { "manual" } else { "auto" };
        let id: String = self.id.iter().map(|b| format!("{b:02X}")).collect();
        Some(format!(
            r#"<?xml version="1.0"?><WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{}</name><SSIDConfig><SSID><hex>{id}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{how}</authentication><encryption>{code}</encryption><useOneX>false</useOneX>{both}</authEncryption>{key}</security></MSM></WLANProfile>"#,
            plain(profile)
        ))
    }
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
    fn only_news_of_the_wanted_one_count() {
        let (done, failed) = (wlan_notification_acm_connection_complete.0 as u32, wlan_notification_acm_connection_attempt_fail.0 as u32);
        let step = |code, profile: &str, reason| Step { code, profile: profile.into(), reason }.says("Home");
        assert_eq!(step(done, "Home", 0), Some(Said::Ends(Ok(()))));
        assert_eq!((step(done, "Home", 0x28002), step(failed, "Home", 0x28002)), (Some(Said::Ends(Err(No::Other))), Some(Said::Failed(No::Other))));
        assert_eq!(step(failed, "Home", WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED), Some(Said::Failed(No::Key)));
        assert_eq!((step(done, "Work", 0), step(wlan_notification_acm_connection_start.0 as u32, "Home", 0)), (None, None));
    }

    /// Windows takes the wish to be told, and to be told no longer. Nothing is joined.
    #[test]
    fn a_network_that_is_not_known_fails_at_once() {
        let Some(w) = Wifi::open() else { return };
        let from = Instant::now();
        assert!(w.join("no such network 5d1c", "no such network 5d1c", None).is_err() && from.elapsed() < Duration::from_secs(5));
        assert!(w.join("no such network 5d1c", "", Some("long enough")).is_err() && from.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn only_what_can_be_a_password_is_one() {
        assert!(fits("12345678") && fits(&"x".repeat(63)) && fits(&"aF".repeat(32)) && fits("with a space"));
        assert!(!fits("1234567") && !fits(&"x".repeat(64)) && !fits("\u{1780}\u{1781}\u{1782}\u{1783}") && !fits(""));
    }

    #[test]
    fn windows_is_told_how_a_network_is_secured() {
        let of = |lock, how, cipher| Safe::of(lock, how, cipher);
        assert_eq!(of(true, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP), Safe::Key("WPA2PSK", "AES"));
        assert_eq!(of(true, DOT11_AUTH_ALGO_RSNA, DOT11_CIPHER_ALGO_CCMP).asks(), "more");
        assert_eq!((of(false, DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE), of(true, DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_WEP)), (Safe::Open, Safe::More));
        let n = Net { name: "a&b".into(), id: b"a&b".to_vec(), safe: Safe::Key("WPA2PSK", "AES"), ..Default::default() };
        let text = n.describe("a&b", Some("<secret>")).unwrap();
        assert!(text.contains("<name>a&amp;b</name>") && text.contains("<hex>612662</hex>") && text.contains("<keyMaterial>&lt;secret&gt;</keyMaterial>"));
        assert!(n.describe("a", None).is_none() && n.describe("a", Some("short")).is_none());
    }

    /// Windows takes each kind, gives it back and forgets it. Nothing is joined, and the
    /// network does not exist.
    #[test]
    #[ignore]
    fn windows_keeps_and_forgets_what_it_is_told() {
        let Some(w) = Wifi::open() else { return };
        let name = "Skylight test 5d1c & <x>";
        assert!(w.kept(name).is_none());
        for safe in [Safe::Open, Safe::Owe, Safe::Key("WPA2PSK", "AES"), Safe::Key("WPAPSK", "TKIP"), Safe::Key("WPA3SAE", "AES")] {
            let n = Net { name: name.into(), id: name.as_bytes().to_vec(), safe, ..Default::default() };
            let told = w.keep(&n.describe(name, Some("not a real one")).unwrap(), 0, false);
            let old = w.kept(name);
            // The way back after another password did not work.
            let back = old.as_ref().map(|(text, flags)| w.keep(text, *flags, true));
            let gone = check(unsafe { WlanDeleteProfile(w.handle, &w.id, &HSTRING::from(name), None) });
            println!("{safe:?} told {told:?} kept {} back {back:?} gone {gone:?}", old.is_some());
            assert!(told.is_err() || old.is_some_and(|o| !o.0.contains("not a real one")) && matches!(back, Some(Ok(()))) && gone.is_ok());
        }
        assert!(w.kept(name).is_none());
    }

    #[test]
    fn the_list_is_in_order_and_each_is_there_once() {
        let n = |name: &str, profile: &str, strong, on| Net { name: name.into(), profile: profile.into(), strong, on, lock: true, ..Default::default() };
        let all = tidy(vec![n("Cafe", "", 90, false), n("", "", 99, false), n("Home", "", 70, false), n("Work", "Work", 20, false), n("Home", "Home", 70, true)]);
        let names: Vec<_> = all.iter().map(|n| (n.name.as_str(), n.on)).collect();
        assert_eq!(names, [("Home", true), ("Work", false), ("Cafe", false)]);
        assert_eq!(all[0].profile, "Home");
    }
}
