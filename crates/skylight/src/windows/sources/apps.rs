//! Programs, names and icons through the Windows shell and registry.

use super::{plain, stem, Browsers, Face};
use crate::sources::media::{accent, decode, Art};
use std::sync::Arc;
use windows::core::{Result, HSTRING, PCWSTR, PWSTR};
use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(super) fn find(id: &str, path: Option<&str>, side: u32) -> Option<Face> {
    let store = if id.contains('!') { packaged(id, side).ok() } else { None };
    let own = path.map(|p| program(p, side));
    // The icon in the program is the one people know. What the store has
    // is a tile, often with a small white logo on a plain colour.
    match (store, own) {
        (Some(store), Some(own)) => Some(Face { icon: own.icon.or(store.icon), ..store }),
        (store, own) => own.or(store),
    }
}

/// Program file of a running process.
pub fn exe(pid: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..len as usize]))
}

/// Program that opens links of this kind, such as "https", for this user.
pub fn opener(kind: &str) -> Option<String> {
    let command = text(HKEY_CURRENT_USER, &format!("SOFTWARE\\Classes\\{kind}\\shell\\open\\command"))?;
    let path = command.trim_start_matches('"').split('"').next()?;
    std::path::Path::new(path).is_file().then(|| path.into())
}

/// Apps from the store that this user has, by their full names.
pub fn packages() -> Vec<String> {
    let place = "SOFTWARE\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";
    children(HKEY_CURRENT_USER, place)
}

/// Apps that have notified this user before, by their ids.
pub fn notified() -> Vec<String> {
    children(HKEY_CURRENT_USER, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings")
}

/// The icon in a program file.
pub fn icon(path: &str, side: u32) -> Option<Art> {
    unsafe { extract(path, side) }
}

impl Browsers {
    pub fn load() -> Self {
        let mut all = vec![];
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for name in children(root, "SOFTWARE\\Clients\\StartMenuInternet") {
                let key = format!("SOFTWARE\\Clients\\StartMenuInternet\\{name}\\shell\\open\\command");
                let command = text(root, &key).unwrap_or_default();
                let path = command.trim_start_matches('"').split('"').next().unwrap_or("");
                all.push((name.to_lowercase(), stem(path)));
            }
        }
        Self(all)
    }
}

fn children(root: HKEY, path: &str) -> Vec<String> {
    let mut found = vec![];
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key).is_err() {
            return found;
        }
        let mut name = [0u16; 256];
        for i in 0.. {
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            found.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    found
}

fn text(root: HKEY, path: &str) -> Option<String> {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    unsafe {
        RegGetValueW(
            root, &HSTRING::from(path), PCWSTR::null(), RRF_RT_REG_SZ, None,
            Some(value.as_mut_ptr() as _), Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    Some(String::from_utf16_lossy(&value).trim_end_matches('\0').into())
}

// Both of these avoid the shell's item objects on purpose: they would load
// about 4 MB of libraries into this process.

fn packaged(id: &str, side: u32) -> Result<Face> {
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(id))?.DisplayInfo()?;
    let size = Size { Width: side as f32, Height: side as f32 };
    let icon = info.GetLogo(size).and_then(|l| decode(&l.into(), side)).ok();
    Ok(Face { name: info.DisplayName()?.to_string_lossy(), icon: icon.map(Arc::new) })
}

fn program(path: &str, side: u32) -> Face {
    let icon = unsafe { extract(path, side) };
    let name = described(path).filter(|n| !n.trim().is_empty());
    Face { name: name.unwrap_or_else(|| plain(path)), icon: icon.map(Arc::new) }
}

unsafe fn extract(path: &str, side: u32) -> Option<Art> {
    unsafe {
        let mut wide = [0u16; 260];
        let text: Vec<u16> = path.encode_utf16().collect();
        wide.get_mut(..text.len()).filter(|_| text.len() < 260)?.copy_from_slice(&text);
        let mut icon = [HICON::default()];
        // Twice the size, so drawing it smooths the edges.
        let side = side as i32 * 2;
        if PrivateExtractIconsW(&wide, 0, side, side, Some(&mut icon), None, 0) != 1 || icon[0].is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let read = GetIconInfo(icon[0], &mut info);
        let _ = DestroyIcon(icon[0]);
        read.ok()?;
        let art = pixels(info.hbmColor);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        art
    }
}

/// The description a program file carries, such as "My Player".
fn described(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as _).ok()?;
        let query = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(data.as_ptr() as _, &HSTRING::from(what), &mut at, &mut len);
            (found.as_bool() && len > 0).then_some((at, len as usize))
        };
        let (language, _) = query("\\VarFileInfo\\Translation")?;
        let language = std::slice::from_raw_parts(language as *const u16, 2);
        let (text, len) =
            query(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language[0], language[1]))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text as *const u16, len));
        // The stated length can run past the end of the text.
        text.split('\0').next().map(Into::into)
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<Art> {
    unsafe {
        let mut info = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _));
        let (w, h) = (info.bmWidth, info.bmHeight);
        if w <= 0 || w != h {
            return None;
        }
        let mut head = BITMAPINFO::default();
        head.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32,
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut head, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        // Some icons come with plain instead of premultiplied alpha.
        if pixels.as_chunks::<4>().0.iter().any(|p| p[..3].iter().any(|v| *v > p[3])) {
            for p in pixels.as_chunks_mut::<4>().0 {
                let alpha = p[3] as u16;
                p[..3].iter_mut().for_each(|v| *v = (*v as u16 * alpha / 255) as u8);
            }
        }
        let accent = accent(&pixels);
        (rows == h).then_some(Art { pixels, side: w as u32, accent })
    }
}
