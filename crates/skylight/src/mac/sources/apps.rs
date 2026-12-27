//! Who an app is: its program file, readable name and icon.

use super::{Art, Browsers, Face};
use crate::sources::media::accent;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use skylight_mac::cf;
use std::sync::Arc;

type Object = Retained<AnyObject>;

/// Program file of a running process.
pub fn exe(pid: u32) -> Option<String> {
    unsafe extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut u8, size: u32) -> i32;
    }
    let mut path = [0u8; 4096];
    let length = unsafe { proc_pidpath(pid as i32, path.as_mut_ptr(), path.len() as u32) };
    (length > 0).then(|| String::from_utf8_lossy(&path[..length as usize]).into_owned())
}

impl Browsers {
    /// The common ones. Each is matched as a part of its bundle identifier.
    pub fn load() -> Self {
        let all = [
            ("com.apple.safari", "safari"),
            ("com.apple.webkit.gpu", "webkit"),
            ("com.google.chrome", "chrome"),
            ("org.mozilla.firefox", "firefox"),
            ("com.microsoft.edgemac", "edgemac"),
            ("com.brave.browser", "brave"),
            ("company.thebrowser.browser", "thebrowser"),
            ("com.operasoftware.opera", "opera"),
            ("com.vivaldi.vivaldi", "vivaldi"),
            ("app.zen-browser.zen", "zen-browser"),
            ("org.chromium.chromium", "chromium"),
        ];
        Self(all.into_iter().map(|(name, stem)| (name.into(), stem.into())).collect())
    }
}

/// Where the app with this bundle identifier is.
fn installed(id: &str) -> Option<String> {
    if !id.contains('.') || id.contains('/') {
        return None;
    }
    unsafe {
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let url: Option<Object> =
            msg_send![&*workspace, URLForApplicationWithBundleIdentifier: &*NSString::from_str(id)];
        let path: Option<Retained<NSString>> = msg_send![&*url?, path];
        path.map(|p| p.to_string())
    }
}

/// The name Finder shows for an app.
pub fn called(path: &str) -> String {
    objc2::rc::autoreleasepool(|_| unsafe {
        let files: Object = msg_send![class!(NSFileManager), defaultManager];
        let name: Retained<NSString> = msg_send![&*files, displayNameAtPath: &*NSString::from_str(path)];
        let name = name.to_string();
        let name = name.strip_suffix(".app").unwrap_or(&name);
        if name.is_empty() { last(path) } else { name.to_owned() }
    })
}

/// The name and icon of the app in this folder.
pub fn face(path: &str, side: u32) -> Face {
    objc2::rc::autoreleasepool(|_| shown(path, side))
}

/// The name and icon Finder shows for a file.
fn shown(path: &str, side: u32) -> Face {
    let name = called(path);
    unsafe {
        let text = NSString::from_str(path);
        let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let icon: Object = msg_send![&*workspace, iconForFile: &*text];
        let mut area = cf::rect(0.0, 0.0, side as f64, side as f64);
        let image: cf::CGImageRef = msg_send![
            &*icon, CGImageForProposedRect: &mut area as *mut cf::CGRect, context: std::ptr::null::<AnyObject>(),
            hints: std::ptr::null::<AnyObject>()
        ];
        let icon = cf::cover(image, side).map(|pixels| {
            let accent = accent(&pixels);
            Arc::new(Art { pixels, side, accent })
        });
        Face { name, icon }
    }
}

pub(super) fn find(id: &str, path: Option<&str>, side: u32) -> Option<Face> {
    objc2::rc::autoreleasepool(|_| {
        // A helper inside an app looks like the app.
        let file = installed(id).or_else(|| path.map(crate::sources::calls::app_of));
        match file {
            Some(file) => Some(shown(&file, side)),
            // Its identifier says more than the first part of it.
            None => id.contains('.').then(|| Face { name: last(id), icon: None }),
        }
    })
}

/// "com.maker.Player" is called "Player".
fn last(id: &str) -> String {
    let name = id.rsplit('.').next().unwrap_or(id);
    name.chars().take(1).flat_map(char::to_uppercase).chain(name.chars().skip(1)).collect()
}
