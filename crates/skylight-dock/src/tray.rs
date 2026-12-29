//! The icons that the taskbar hides, for a panel of the dock. Windows has no way to
//! ask for them. They only are in a small window of its own while that is open, so it
//! is opened without being seen.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Tray {
    all: IUIAutomation,
    arrow: IUIAutomationElement,
}

static SHUT: Mutex<Option<Instant>> = Mutex::new(None);

fn window() -> Option<HWND> {
    unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None) }.ok()
}

fn open() -> bool {
    window().is_some_and(|h| {
        let mut away = 0u32;
        let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut away).cast(), 4) };
        away == 0 && unsafe { IsWindowVisible(h) }.as_bool()
    })
}

/// Shows that window to the user, or not. It works the same either way.
pub fn seen(on: bool) {
    let Some(h) = window() else { return };
    unsafe {
        let how = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let with = if on { how & !((WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize) } else { how | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize };
        if with != how {
            SetWindowLongPtrW(h, GWL_EXSTYLE, with);
        }
        if !on {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        }
    }
}

fn until(most: u64, done: impl Fn() -> bool) -> bool {
    let from = Instant::now();
    while !done() {
        if from.elapsed() > Duration::from_millis(most) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    true
}

impl Tray {
    fn new() -> Result<Self> {
        unsafe {
            let all: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let bar = all.ElementFromHandle(FindWindowW(w!("Shell_TrayWnd"), None)?)?;
            let is = all.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("SystemTray.NormalButton"))?;
            Ok(Self { arrow: bar.FindFirst(TreeScope_Descendants, &is)?, all })
        }
    }

    /// Opens or closes it, as a click on the arrow in the taskbar does.
    fn press(&self) -> Result<()> {
        unsafe {
            if let Ok(p) = self.arrow.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                return p.Invoke();
            }
            self.arrow.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?.Toggle()
        }
    }

    fn icons(&self) -> Result<Vec<(String, IUIAutomationElement)>> {
        unsafe {
            let top = self.all.ElementFromHandle(window().ok_or(E_FAIL)?)?;
            let is = self.all.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("NotifyItemIcon"))?;
            let found = top.FindAll(TreeScope_Descendants, &is)?;
            (0..found.Length()?).map(|i| {
                let one = found.GetElement(i)?;
                Ok((String::from_utf16_lossy(&one.CurrentName()?), one))
            }).collect()
        }
    }

    /// Opens it unseen, and waits for all that is in it.
    fn unfold(&self) -> Result<Vec<(String, IUIAutomationElement)>> {
        // It can only open once it has closed.
        self.fold();
        seen(false);
        self.press()?;
        // The very first time there was no window yet that could be made unseen.
        let there = until(1500, open);
        seen(false);
        let mut all = vec![];
        let ready = there && until(700, || self.icons().is_ok_and(|a| !a.is_empty()));
        if ready {
            all = self.icons()?;
        }
        Ok(all)
    }

    /// Closes it. That takes a moment, in which another click would open it again.
    fn shut(&self) {
        let mut last = SHUT.lock().unwrap_or_else(|e| e.into_inner());
        if open() && last.is_none_or(|l| l.elapsed() > Duration::from_millis(900)) {
            *last = Some(Instant::now());
            let _ = self.press();
        }
    }

    fn fold(&self) {
        if open() {
            self.shut();
            until(900, || !open());
            // For its last picture.
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

/// An icon with what the app says about it, its place among those with the same
/// text, and its picture.
pub struct Icon {
    pub name: String,
    pub nth: usize,
    pub picture: Option<Vec<u8>>,
}

/// All that are hidden. `side` is the size of the pictures. None if Windows does not
/// let us look, and then its own window has to do.
pub fn list(side: u32, stay: bool) -> Option<Vec<Icon>> {
    let t = Tray::new().ok()?;
    let names: Vec<String> = t.unfold().map(|a| a.into_iter().map(|a| a.0).collect()).unwrap_or_default();
    if stay && !names.is_empty() {
        t.shut();
    } else {
        t.fold();
        seen(true);
    }
    if names.is_empty() {
        return None;
    }
    let known = known();
    let of = pair(&names, &known);
    Some(names.iter().enumerate().map(|(i, name)| Icon {
        name: name.clone(), nth: names[..i].iter().filter(|n| *n == name).count(),
        picture: of[i].and_then(|k| picture(&known[k].id, side)),
    }).collect())
}

/// A click on one of them, with the left or the right button.
pub fn click(name: &str, nth: usize, right: bool, stay: bool) -> Result<()> {
    let t = Tray::new()?;
    let all = t.unfold()?;
    // What it says may have changed since, but rarely all of it.
    let same = all.iter().filter(|a| a.0 == name).nth(nth).or_else(|| all.iter().find(|a| first(&a.0) == first(name)));
    let done = match same {
        Some((_, one)) => unsafe {
            if right {
                one.cast::<IUIAutomationElement3>()?.ShowContextMenu()
            } else {
                one.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()
            }
        },
        None => Err(E_FAIL.into()),
    };
    // It closes by itself as soon as the app shows something. A menu would close with
    // it, so that is left alone.
    let menu = || unsafe { FindWindowW(w!("#32768"), None) }.is_ok_and(|m| unsafe { IsWindowVisible(m) }.as_bool());
    let from = Instant::now();
    while open() && from.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(60));
        if done.is_err() || !menu() && from.elapsed() > Duration::from_millis(900) {
            t.fold();
            break;
        }
    }
    if !stay {
        seen(true);
    }
    done
}

/// An icon that Windows has seen before, running or not.
#[derive(Default)]
struct Known {
    id: String,
    /// What it said when it was new, and its program.
    says: String,
    exe: String,
}

const PLACE: &str = "Control Panel\\NotifyIconSettings";

/// In the order that they are shown in.
fn known() -> Vec<Known> {
    let order = bytes(PLACE, w!("UIOrderList"), RRF_RT_REG_BINARY).unwrap_or_default();
    order.chunks_exact(8).map(|c| {
        let id = u64::from_le_bytes(c.try_into().unwrap_or_default()).to_string();
        let text = |what| {
            let all = bytes(&format!("{PLACE}\\{id}"), what, RRF_RT_REG_SZ).unwrap_or_default();
            let wide: Vec<u16> = all.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&wide)
        };
        Known { says: text(w!("InitialTooltip")), exe: text(w!("ExecutablePath")), id }
    }).collect()
}

fn bytes(place: &str, what: PCWSTR, how: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    unsafe {
        let (place, mut size) = (HSTRING::from(place), 0);
        RegGetValueW(HKEY_CURRENT_USER, &place, what, how, None, None, Some(&mut size)).ok().ok()?;
        let mut all = vec![0u8; size as usize];
        RegGetValueW(HKEY_CURRENT_USER, &place, what, how, None, Some(all.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
        all.truncate(size as usize);
        Some(all)
    }
}

fn picture(id: &str, side: u32) -> Option<Vec<u8>> {
    let file = bytes(&format!("{PLACE}\\{id}"), w!("IconSnapshot"), RRF_RT_REG_BINARY).filter(|f| !f.is_empty())?;
    crate::ask::media::picture(&unsafe { SHCreateMemStream(Some(&file)) }?, side).ok()
}

pub fn first(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_lowercase()
}

/// Finds which of the known ones each icon is. Windows does not tell, but both are in
/// the same order, and most texts begin with the name of the app.
fn pair(names: &[String], known: &[Known]) -> Vec<Option<usize>> {
    let word = |t: &str| t.split(|c: char| !c.is_alphanumeric()).find(|w| w.chars().count() > 2).map(str::to_string);
    let like = |name: &str, k: &Known| {
        let (a, b) = (first(name), first(&k.says));
        if a.is_empty() {
            0
        } else if name.trim() == k.says.trim() {
            4
        } else if a == b {
            3
        } else if word(&a).is_some_and(|w| word(&b) == Some(w)) {
            2
        } else {
            word(&a).is_some_and(|w| k.exe.to_lowercase().contains(&w)) as u32
        }
    };
    // The best way through both lists, as far as there is one.
    let (n, m) = (names.len(), known.len());
    let mut best = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for k in (0..m).rev() {
            let with = match like(&names[i], &known[k]) { 0 => 0, l => l + best[i + 1][k + 1] };
            best[i][k] = with.max(best[i + 1][k]).max(best[i][k + 1]);
        }
    }
    let (mut out, mut i, mut k) = (vec![None; n], 0, 0);
    while i < n && k < m {
        let l = like(&names[i], &known[k]);
        if l > 0 && best[i][k] == l + best[i + 1][k + 1] {
            out[i] = Some(k);
            (i, k) = (i + 1, k + 1);
        } else if best[i][k] == best[i][k + 1] {
            k += 1;
        } else {
            i += 1;
        }
    }
    // The order may be another one. A good match counts all the same.
    for i in 0..n {
        if out[i].is_none() {
            out[i] = (0..m).filter(|k| !out.contains(&Some(*k))).map(|k| (like(&names[i], &known[k]), k)).filter(|l| l.0 > 1).max_by_key(|l| (l.0, std::cmp::Reverse(l.1))).map(|l| l.1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_find_their_pictures() {
        let k = |says: &str, exe: &str| Known { says: says.into(), exe: exe.into(), ..Default::default() };
        let known = [k("Old", "a.exe"), k("Chat", "chat.exe"), k("", "C:\\x\\Player.exe"), k("Chat", "chat2.exe"), k("Power tools\n1.0", "p.exe"), k("", "z.exe")];
        let find = |names: &[&str]| pair(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), &known);
        assert_eq!(find(&["Chat", "Player - a song", "Chat", "Power tools\n2.0"]), [Some(1), Some(2), Some(3), Some(4)]);
        assert_eq!(find(&["Something", "", "Old"]), [None, None, Some(0)]);
        assert_eq!(find(&["Power tools\n1.0", "Chat"]), [Some(4), Some(1)], "in another order");
        assert!(find(&[]).is_empty());
    }

    /// Opens the box of Windows unseen. How many there are depends on the computer.
    #[test]
    #[ignore]
    fn hidden_icons_are_listed() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for _ in 0..3 {
            let from = Instant::now();
            let all = list(48, true).unwrap();
            println!("{} icons, {} with a picture, in {:?}", all.len(), all.iter().filter(|i| i.picture.is_some()).count(), from.elapsed());
        }
        assert!(until(900, || !open()));
        seen(true);
    }

    /// Needs an icon called "Skylight test icon", which writes down what it is told.
    #[test]
    #[ignore]
    fn clicks_arrive() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for right in [false, true, false, true] {
            let from = Instant::now();
            println!("right {right}: {:?}, {:?}", click("Skylight test icon", 0, right, false), from.elapsed());
            assert!(!open());
        }
        assert!(click("There is none like this", 0, false, false).is_err());
    }
}
