//! What only the shell of Windows knows. Runs in the helper, see there.

use serde_json::{json, Value};
use std::path::Path;
use windows::core::{w, Result, BSTR, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type Picture = (Vec<u8>, u32);

/// Something that search can find besides files.
struct Entry {
    name: String,
    id: String,
}

pub struct Shell {
    /// Name and program of an id.
    known: std::collections::HashMap<String, (String, String)>,
    apps: Option<Vec<Entry>>,
    index: Option<IDispatch>,
}

impl Shell {
    pub fn open() -> Self {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self { known: Default::default(), apps: None, index: None }
    }

    /// The buttons on the taskbar in their order: id, name, and what a number or
    /// sign on it means.
    pub fn bar(&mut self) -> Vec<Value> {
        let mut all = unsafe { buttons() }.unwrap_or_default();
        let links = links();
        for b in &mut all {
            let id = b["id"].as_str().unwrap_or_default().to_string();
            if !self.known.contains_key(&id) {
                let found = (self.name(&id, ""), unsafe { target(&place(&id)) }.unwrap_or_default());
                self.known.insert(id.clone(), found);
            }
            let (name, exe) = &self.known[&id];
            (b["app"], b["exe"]) = (json!(name), json!(exe));
            // What was pinned by hand is also a link in a folder.
            let says = b["name"].as_str().unwrap_or_default();
            if let Some((stem, link)) = links.iter().filter(|l| says.starts_with(&l.0)).max_by_key(|l| l.0.len()) {
                b["link"] = json!(link);
                if name.is_empty() {
                    b["app"] = json!(stem);
                }
            } else if name.is_empty() {
                // Such as "Browser - 1 running window", in any language.
                b["app"] = json!(says.rsplit_once(" - ").map_or(says, |s| s.0));
            }
        }
        all
    }

    /// Opens the icons that the taskbar hides.
    pub fn tray(&self) {
        let _ = unsafe { overflow() };
    }

    /// `side` is what is wanted. It may come smaller, if there is no larger one.
    pub fn icon(&self, own: &str, id: &str, exe: &str, window: i64, side: u32) -> Option<Picture> {
        // An app that brings its own, such as a browser with a profile.
        if let Some((path, n)) = own.rsplit_once(',') {
            if let Some(found) = unsafe { extract(path.trim_matches('"'), n.trim().parse().unwrap_or(0), side) } {
                return Some(found);
            }
        }
        [place(id), id.into(), exe.into()].iter().filter(|p| !p.is_empty()).find_map(|p| unsafe { image(p, side) })
            .or_else(|| unsafe { shown(HWND(window as _)) })
    }

    pub fn name(&self, id: &str, exe: &str) -> String {
        let named = |what: &str| unsafe {
            if what.is_empty() {
                return None;
            }
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(what), None).ok()?;
            text(&item, SIGDN_NORMALDISPLAY).ok()
        };
        named(&place(id)).or_else(|| described(exe)).or_else(|| named(exe))
            .map(|n| n.strip_suffix(".exe").map(Into::into).unwrap_or(n))
            .unwrap_or_default()
    }

    /// Starts an app, or a file with it.
    pub fn start(&self, id: &str, run: &str, exe: &str, file: &str) -> Result<()> {
        let there = |p: &str| unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None) }.is_ok();
        if !file.is_empty() {
            let program = if Path::new(exe).is_file() { exe.to_string() } else { String::new() };
            return if program.is_empty() { open(file, "") } else { open(&program, &format!("\"{file}\"")) };
        }
        if !id.is_empty() && there(&place(id)) {
            return open(&place(id), "");
        }
        if !run.is_empty() {
            let (program, rest) = split(run);
            if open(program, rest).is_ok() {
                return Ok(());
            }
        }
        // An id can also be a program, a folder of the shell or an address.
        open(if exe.is_empty() { id } else { exe }, "")
    }

    /// Opens files with an app.
    pub fn with(&self, id: &str, exe: &str, files: &[&str]) -> Result<()> {
        if Path::new(exe).is_file() {
            let all: Vec<String> = files.iter().map(|f| format!("\"{f}\"")).collect();
            return open(exe, &all.join(" "));
        }
        unsafe {
            let items: Vec<IShellItem> = files.iter().filter_map(|f| SHCreateItemFromParsingName(&HSTRING::from(*f), None).ok()).collect();
            let start: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            for item in items {
                let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
                start.ActivateForFile(&HSTRING::from(id), &one, w!("open"))?;
            }
            Ok(())
        }
    }

    /// Puts files into the bin, from where they can be taken out again.
    pub fn bin(&self, files: &[&str]) -> Result<()> {
        unsafe {
            let all: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            all.SetOperationFlags(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION)?;
            for f in files {
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(*f), None)?;
                all.DeleteItem(&item, None)?;
            }
            all.PerformOperations()
        }
    }

    /// Puts files into a folder, as Explorer does: they move if they stay on the same
    /// disk. Windows itself asks if one is there already, and can undo it.
    pub fn put(&self, folder: &str, files: &[&str]) -> Result<()> {
        unsafe {
            let all: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            all.SetOperationFlags(FOF_ALLOWUNDO)?;
            let to: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None)?;
            for f in files.iter().filter(|f| !stays(f, folder)) {
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(*f), None)?;
                if disk(f) == disk(folder) {
                    all.MoveItem(&item, &to, None, None)?;
                } else {
                    all.CopyItem(&item, &to, None, None)?;
                }
            }
            all.PerformOperations()
        }
    }

    /// Windows asks before it does.
    pub fn empty(&self) {
        let _ = unsafe { SHEmptyRecycleBinW(None, None, 0) };
    }

    /// Apps first, then settings.
    /// What Start shows: apps used often, files from lately, and all apps by name.
    pub fn start_with(&mut self) -> Value {
        const APPS: usize = 12;
        const FILES: usize = 4;
        let all = self.apps.get_or_insert_with(|| unsafe { list() }.unwrap_or_default());
        let one = |a: &Entry| json!([a.name, a.id]);
        let often: Vec<Value> = crate::often::apps().iter().filter_map(|id| all.iter().find(|a| a.id.to_lowercase() == *id)).take(APPS).map(one).collect();
        let mut files: Vec<(String, String)> = vec![];
        for link in crate::often::links() {
            let Ok(to) = (unsafe { target(&link.to_string_lossy()) }) else { continue };
            // Looking for one on another computer could take long.
            let there = !to.starts_with("\\\\") && Path::new(&to).is_file();
            if there && !files.iter().any(|f| f.1 == to) {
                files.push((to.rsplit('\\').next().unwrap_or_default().into(), to));
            }
            if files.len() == FILES {
                break;
            }
        }
        let mut names: Vec<&Entry> = all.iter().collect();
        names.sort_by_key(|a| a.name.to_lowercase());
        json!({ "start": names.into_iter().map(one).collect::<Vec<_>>(), "often": often, "files": files })
    }

    /// The program of an app.
    pub fn exe(&self, id: &str) -> String {
        unsafe { target(&place(id)) }.unwrap_or_default()
    }

    pub fn apps(&mut self, typed: &str) -> Vec<Value> {
        let typed = typed.trim();
        if typed.is_empty() {
            return vec![];
        }
        let apps = self.apps.get_or_insert_with(|| unsafe { list() }.unwrap_or_default());
        let mut found: Vec<Value> = crate::search::best(apps.iter().map(|a| a.name.as_str()), typed, 6)
            .map(|i| json!({ "kind": "app", "name": apps[i].name, "id": apps[i].id }))
            .collect();
        found.extend(
            crate::search::best(crate::search::PAGES.iter().map(|p| p.0), typed, 3)
                .map(|i| json!({ "kind": "page", "name": crate::search::PAGES[i].0, "id": crate::search::PAGES[i].1 })),
        );
        found
    }

    /// Files by name, then by what is in them.
    pub fn find(&mut self, typed: &str) -> Vec<Value> {
        self.files(typed).unwrap_or_default()
    }

    fn files(&mut self, typed: &str) -> Result<Vec<Value>> {
        let Some((names, inside)) = crate::search::questions(typed) else { return Ok(vec![]) };
        unsafe {
            if self.index.is_none() {
                let index: IDispatch = CoCreateInstance(&CLSIDFromProgID(w!("ADODB.Connection"))?, None, CLSCTX_INPROC_SERVER)?;
                let by = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";
                call(&index, "Open", DISPATCH_METHOD, vec![by.into()])?;
                self.index = Some(index);
            }
            let Some(index) = &self.index else { return Ok(vec![]) };
            let mut all: Vec<Value> = vec![];
            for ask in [names, inside] {
                // Enough of the user's own were found already.
                if all.iter().filter(|a| !crate::search::machinery(a["id"].as_str().unwrap_or_default())).count() >= 7 {
                    break;
                }
                // Without any result there is nothing to read, which is an error here.
                let Ok(rows) = call(index, "Execute", DISPATCH_METHOD, vec![ask.as_str().into()]) else { continue };
                let rows = IDispatch::try_from(&rows)?;
                let Ok(rows) = call(&rows, "GetString", DISPATCH_METHOD, vec![2.into(), 12.into(), "\u{1f}".into(), "\u{1e}".into(), "".into()]) else { continue };
                for row in plain(&BSTR::try_from(&rows)?).split('\u{1e}') {
                    let Some((name, path)) = row.split_once('\u{1f}') else { continue };
                    if !path.is_empty() && all.iter().all(|a| a["id"] != path) {
                        all.push(json!({ "kind": "file", "name": name, "id": path }));
                    }
                }
            }
            // This keeps the order otherwise.
            all.sort_by_key(|a| crate::search::machinery(a["id"].as_str().unwrap_or_default()));
            all.truncate(8);
            Ok(all)
        }
    }
}

fn disk(path: &str) -> Option<String> {
    Path::new(path).components().next().map(|c| c.as_os_str().to_ascii_lowercase().to_string_lossy().into_owned())
}

/// It is in that folder already, or is that folder.
fn stays(file: &str, folder: &str) -> bool {
    let same = |p: &Path| p.as_os_str().eq_ignore_ascii_case(Path::new(folder).as_os_str());
    same(Path::new(file)) || Path::new(file).parent().is_some_and(same)
}

/// The newest in a folder, and how many more there are.
pub fn inside(folder: &str) -> Option<(Vec<Value>, usize)> {
    use std::os::windows::fs::MetadataExt;
    /// As many as fit into a grid.
    const MOST: usize = 20;
    // Hidden, or part of Windows.
    const AWAY: u32 = 2 | 4;
    let mut all: Vec<_> = std::fs::read_dir(folder).ok()?.flatten()
        .filter_map(|f| Some((f.metadata().ok().filter(|m| m.file_attributes() & AWAY == 0)?.modified().ok()?, f.path()))).collect();
    all.sort_by(|a, b| b.cmp(a));
    let more = all.len().saturating_sub(MOST);
    let show = |p: std::path::PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = name.strip_suffix(".lnk").or(name.strip_suffix(".url")).unwrap_or(&name).to_string();
        json!({ "name": name, "path": p.to_string_lossy() })
    };
    Some((all.into_iter().take(MOST).map(|f| show(f.1)).collect(), more))
}

fn links() -> Vec<(String, String)> {
    let base = std::env::var("APPDATA").unwrap_or_default();
    let all = std::fs::read_dir(format!("{base}\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar"));
    all.into_iter().flatten().flatten().filter_map(|f| {
        let path = f.path();
        (path.extension()? == "lnk").then_some(())?;
        Some((path.file_stem()?.to_str()?.to_string(), path.to_str()?.to_string()))
    }).collect()
}

fn plain(text: &BSTR) -> String {
    String::from_utf16_lossy(text)
}

fn place(id: &str) -> String {
    // Only an id is one of an app there. The rest are files and places.
    if id.is_empty() || id.contains(":") || id.starts_with("\\\\") { id.into() } else { format!("shell:AppsFolder\\{id}") }
}

/// The program of a command line, and the rest of it.
pub fn split(run: &str) -> (&str, &str) {
    let run = run.trim();
    if let Some(rest) = run.strip_prefix('"') {
        return rest.split_once('"').map_or((rest, ""), |(p, r)| (p, r.trim()));
    }
    // A path with spaces may stand there without quotes.
    match run.to_ascii_lowercase().find(".exe") {
        Some(at) => (&run[..at + 4], run[at + 4..].trim()),
        None => run.split_once(' ').unwrap_or((run, "")),
    }
}

fn open(what: &str, with: &str) -> Result<()> {
    run(what, with, PCWSTR::null())
}

/// Starts it with all rights. Windows asks first.
pub fn admin(what: &str) -> Result<()> {
    run(what, "", w!("runas"))
}

fn run(what: &str, with: &str, how: PCWSTR) -> Result<()> {
    let (what, with) = (HSTRING::from(what), HSTRING::from(with));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: how,
        lpFile: PCWSTR(what.as_ptr()),
        lpParameters: PCWSTR(with.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }
}

unsafe fn text(item: &IShellItem, what: SIGDN) -> Result<String> {
    unsafe {
        let text = item.GetDisplayName(what)?;
        let read = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(read.unwrap_or_default())
    }
}

/// The apps of the Start menu.
unsafe fn list() -> Result<Vec<Entry>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut found = vec![];
        loop {
            let mut next = [None];
            let _ = all.Next(&mut next, None);
            let [Some(item)] = next else { break };
            let (Ok(name), Ok(id)) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            if crate::search::starts(&name, &id) {
                found.push(Entry { name, id });
            }
        }
        Ok(found)
    }
}

/// The description that a program carries, such as "My Player".
fn described(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    let path = HSTRING::from(path);
    unsafe {
        let mut data = vec![0u8; GetFileVersionInfoSizeW(&path, None) as usize];
        GetFileVersionInfoW(&path, None, data.len() as u32, data.as_mut_ptr().cast()).ok()?;
        let query = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(what), &mut at, &mut len);
            (found.as_bool() && len > 0).then_some((at, len as usize))
        };
        let (language, _) = query("\\VarFileInfo\\Translation")?;
        let language = std::slice::from_raw_parts(language as *const u16, 2);
        let (text, len) = query(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language[0], language[1]))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text as *const u16, len));
        text.split('\0').next().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// The program behind an entry of the Start menu.
unsafe fn target(what: &str) -> Result<String> {
    const LINK: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(what), None)?;
        let text = item.GetString(&LINK)?;
        let read = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(read.unwrap_or_default())
    }
}

/// The picture that Explorer shows for it.
unsafe fn image(what: &str, side: u32) -> Option<Picture> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(what), None).ok()?;
        let size = SIZE { cx: side as i32, cy: side as i32 };
        let bitmap = item.GetImage(size, SIIGBF_RESIZETOFIT | SIIGBF_ICONONLY).ok()?;
        let found = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        found
    }
}

/// Whether something is in the bin.
pub fn full() -> bool {
    let mut about = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut about) }.is_ok() && about.i64NumItems > 0
}

/// The icon that a window has, where nothing better is known.
unsafe fn shown(window: HWND) -> Option<Picture> {
    unsafe {
        if window.is_invalid() {
            return None;
        }
        let mut found = 0;
        SendMessageTimeoutW(window, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 200, Some(&mut found));
        if found == 0 {
            found = GetClassLongPtrW(window, GCLP_HICON);
        }
        let mut info = ICONINFO::default();
        GetIconInfo(HICON(found as _), &mut info).ok()?;
        let picture = pixels(info.hbmColor);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        picture
    }
}

unsafe fn extract(path: &str, n: i32, side: u32) -> Option<Picture> {
    unsafe {
        let mut wide = [0u16; 260];
        let text: Vec<u16> = path.encode_utf16().collect();
        wide.get_mut(..text.len()).filter(|_| text.len() < 260)?.copy_from_slice(&text);
        let mut icon = [HICON::default()];
        if PrivateExtractIconsW(&wide, n, side as i32, side as i32, Some(&mut icon), None, 0) != 1 || icon[0].is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let read = GetIconInfo(icon[0], &mut info);
        let _ = DestroyIcon(icon[0]);
        read.ok()?;
        let found = pixels(info.hbmColor);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        found
    }
}

/// Premultiplied BGRA, made square.
unsafe fn pixels(bitmap: HBITMAP) -> Option<Picture> {
    let (all, w, h) = unsafe {
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) == 0 {
            return None;
        }
        let (w, h) = (about.bmWidth, about.bmHeight.abs());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut all = vec![0u8; (w * h * 4) as usize];
        let screen = GetDC(None);
        let rows = GetDIBits(screen, bitmap, 0, h as u32, Some(all.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows != h || w == 0 || h == 0 {
            return None;
        }
        (all, w as usize, h as usize)
    };
    let side = w.max(h);
    let (left, top) = ((side - w) / 2, (side - h) / 2);
    let mut out = vec![0u8; side * side * 4];
    for (y, row) in all.chunks_exact(w * 4).enumerate() {
        let from = ((y + top) * side + left) * 4;
        out[from..from + w * 4].copy_from_slice(row);
    }
    // Some come with plain instead of premultiplied alpha.
    if out.as_chunks::<4>().0.iter().any(|p| p[..3].iter().any(|v| *v > p[3])) {
        for p in out.as_chunks_mut::<4>().0 {
            let alpha = p[3] as u16;
            p[..3].iter_mut().for_each(|v| *v = (*v as u16 * alpha / 255) as u8);
        }
    }
    out.iter().skip(3).step_by(4).any(|a| *a > 0).then_some((out, side as u32))
}

unsafe fn taskbar() -> Result<(IUIAutomation, IUIAutomationElement)> {
    unsafe {
        let all: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let bar = all.ElementFromHandle(crate::bar::window().ok_or(E_FAIL)?)?;
        Ok((all, bar))
    }
}

unsafe fn buttons() -> Result<Vec<Value>> {
    unsafe {
        let (all, bar) = taskbar()?;
        // Everything in one go, as each question goes to Explorer and back.
        let want = all.CreateCacheRequest()?;
        for what in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_HelpTextPropertyId] {
            want.AddProperty(what)?;
        }
        let found = bar.FindAllBuildCache(TreeScope_Descendants, &all.CreateTrueCondition()?, &want)?;
        let mut out = vec![];
        for i in 0..found.Length()? {
            let one = found.GetElement(i)?;
            let id = plain(&one.CachedAutomationId()?);
            // The id itself is the same in every language.
            if let Some(id) = id.strip_prefix("Appid: ") {
                out.push(json!({ "id": id, "name": plain(&one.CachedName()?), "help": plain(&one.CachedHelpText()?) }));
            }
        }
        Ok(out)
    }
}

unsafe fn overflow() -> Result<()> {
    unsafe {
        let (all, bar) = taskbar()?;
        let is = |what, text: &str| all.CreatePropertyCondition(what, &VARIANT::from(text));
        let one = bar.FindFirst(TreeScope_Descendants, &is(UIA_ClassNamePropertyId, "SystemTray.NormalButton")?)?;
        if let Ok(p) = one.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return p.Invoke();
        }
        one.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?.Toggle()
    }
}

/// Calls something by its name. Arguments are in their usual order.
unsafe fn call(on: &IDispatch, name: &str, how: DISPATCH_FLAGS, mut with: Vec<VARIANT>) -> Result<VARIANT> {
    unsafe {
        let name = HSTRING::from(name);
        let mut id = 0;
        on.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 0, &mut id)?;
        with.reverse();
        let with = DISPPARAMS { rgvarg: with.as_mut_ptr(), cArgs: with.len() as u32, ..Default::default() };
        let mut out = VARIANT::default();
        on.Invoke(id, &GUID::zeroed(), 0, how, &with, Some(&mut out), None, None)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_into_a_folder_and_are_listed() {
        let base = std::env::temp_dir().join(format!("skylight-dock-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        for n in ["a.txt", "b.lnk"] {
            std::fs::write(from.join(n), n).unwrap();
        }
        let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let (a, b, folder) = (text(&from.join("a.txt")), text(&from.join("b.lnk")), text(&to));
        std::thread::spawn({
            let folder = folder.clone();
            move || {
                let shell = Shell::open();
                shell.put(&folder, &[&a, &b]).unwrap();
                // What is there already stays, and a folder does not go into itself.
                shell.put(&folder, &[&format!("{folder}\\a.txt"), &folder]).ok();
            }
        }).join().unwrap();
        let (all, more) = inside(&folder).unwrap();
        let mut names: Vec<_> = all.iter().map(|f| f["name"].as_str().unwrap()).collect();
        names.sort();
        assert_eq!((names, more), (vec!["a.txt", "b"], 0));
        assert!(inside(&text(&from)).unwrap().0.is_empty() && inside(&text(&base.join("gone"))).is_none());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_command_line_is_taken_apart() {
        assert_eq!(split("\"C:\\A b\\c.exe\" --x \"y z\""), ("C:\\A b\\c.exe", "--x \"y z\""));
        assert_eq!(split("C:\\A b\\c.EXE --x"), ("C:\\A b\\c.EXE", "--x"));
        assert_eq!(split("notepad"), ("notepad", ""));
        assert_eq!(split("thing one two"), ("thing", "one two"));
    }

    #[test]
    fn this_computer_is_read() {
        let mut s = Shell::open();
        let bar = s.bar();
        println!("{bar:#?}");
        for b in &bar {
            let id = b["id"].as_str().unwrap();
            println!("{id}: {:?} {:?}", s.name(id, ""), s.icon("", id, "", 0, 96).map(|i| i.1));
        }
        for typed in ["note", "skylight", "bluetooth"] {
            let start = std::time::Instant::now();
            println!("{typed}: {:#?} in {:?}", s.apps(typed), start.elapsed());
            println!("{typed}: {:#?} in {:?}", s.find(typed), start.elapsed());
        }
    }
}
