//! The pasteboard, which holds what was copied.

use crate::cf::{self, Owned};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::path::{Path, PathBuf};

pub const TEXT: &str = "public.utf8-plain-text";
pub const PNG: &str = "public.png";
pub const FILE: &str = "public.file-url";
pub const LINK: &str = "public.url";

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSPasteboardNameDrag: *const AnyObject;
}

pub struct Board(Retained<AnyObject>);

impl Board {
    /// The one that every app copies to.
    pub fn general() -> Self {
        Self(unsafe { msg_send![class!(NSPasteboard), generalPasteboard] })
    }

    /// The one with what is dragged now, or was last.
    pub fn dragged() -> Self {
        Self(unsafe { msg_send![class!(NSPasteboard), pasteboardWithName: NSPasteboardNameDrag] })
    }

    pub(crate) fn of(it: Retained<AnyObject>) -> Self {
        Self(it)
    }

    /// One that nobody else knows of.
    pub fn unique() -> Self {
        Self(unsafe { msg_send![class!(NSPasteboard), pasteboardWithUniqueName] })
    }

    pub fn object(&self) -> &AnyObject {
        &self.0
    }

    /// Grows whenever something is copied. Looking at it reads nothing.
    pub fn count(&self) -> isize {
        unsafe { msg_send![&*self.0, changeCount] }
    }

    /// The names of all that is offered.
    pub fn kinds(&self) -> Vec<String> {
        unsafe {
            let all: Option<Retained<AnyObject>> = msg_send![&*self.0, types];
            let Some(all) = all else { return vec![] };
            let count: usize = msg_send![&*all, count];
            (0..count)
                .map(|i| {
                    let name: Retained<NSString> = msg_send![&*all, objectAtIndex: i];
                    name.to_string()
                })
                .collect()
        }
    }

    pub fn text(&self) -> Option<String> {
        let text: Option<Retained<NSString>> = unsafe { msg_send![&*self.0, stringForType: &*NSString::from_str(TEXT)] };
        text.map(|t| t.to_string())
    }

    pub fn bytes(&self, kind: &str) -> Option<Vec<u8>> {
        let data: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.0, dataForType: &*NSString::from_str(kind)] };
        data.map(|d| bytes_of(&d))
    }

    /// This kind of every thing that is on it.
    pub fn each(&self, kind: &str) -> Vec<String> {
        unsafe {
            let all: Option<Retained<AnyObject>> = msg_send![&*self.0, pasteboardItems];
            let Some(all) = all else { return vec![] };
            let count: usize = msg_send![&*all, count];
            (0..count)
                .filter_map(|i| {
                    let item: Retained<AnyObject> = msg_send![&*all, objectAtIndex: i];
                    let text: Option<Retained<NSString>> = msg_send![&*item, stringForType: &*NSString::from_str(kind)];
                    text.map(|t| t.to_string())
                })
                .collect()
        }
    }

    /// Where the files are that are on it.
    pub fn files(&self) -> Vec<PathBuf> {
        self.each(FILE).iter().filter_map(|address| path_of(address)).collect()
    }

    pub fn add_files(&self, files: &[PathBuf]) {
        let all: Vec<_> = files.iter().filter_map(|f| url_of(f)).collect();
        unsafe {
            let list: Retained<AnyObject> = msg_send![class!(NSMutableArray), array];
            for url in &all {
                let _: () = msg_send![&*list, addObject: &**url];
            }
            let _: Bool = msg_send![&*self.0, writeObjects: &*list];
        }
    }

    pub fn clear(&self) {
        let _: isize = unsafe { msg_send![&*self.0, clearContents] };
    }

    pub fn add_text(&self, kind: &str, text: &str) {
        let (kind, text) = (NSString::from_str(kind), NSString::from_str(text));
        let _: Bool = unsafe { msg_send![&*self.0, setString: &*text, forType: &*kind] };
    }

    pub fn add_bytes(&self, kind: &str, bytes: &[u8]) {
        let data = data(bytes);
        let _: Bool = unsafe { msg_send![&*self.0, setData: object(&data), forType: &*NSString::from_str(kind)] };
    }
}

/// Finder may name a file by its number, which leads to its path.
fn path_of(address: &str) -> Option<PathBuf> {
    unsafe {
        let url: Option<Retained<AnyObject>> = msg_send![class!(NSURL), URLWithString: &*NSString::from_str(address)];
        let url: Option<Retained<AnyObject>> = msg_send![&*url?, filePathURL];
        let path: Option<Retained<NSString>> = msg_send![&*url?, path];
        path.map(|p| PathBuf::from(p.to_string()))
    }
}

pub(crate) fn url_of(file: &Path) -> Option<Retained<AnyObject>> {
    unsafe { msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(file.to_str()?)] }
}

/// What an NSData holds, which is a CFData under another name.
pub fn bytes_of(data: &AnyObject) -> Vec<u8> {
    let data = data as *const AnyObject as cf::CFDataRef;
    unsafe {
        let (from, long) = (cf::CFDataGetBytePtr(data), cf::CFDataGetLength(data));
        if from.is_null() || long <= 0 { vec![] } else { std::slice::from_raw_parts(from, long as usize).to_vec() }
    }
}

pub fn data(bytes: &[u8]) -> Owned {
    Owned(unsafe { cf::CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) })
}

/// The same as an object, for as long as it is held.
pub fn object(it: &Owned) -> &AnyObject {
    unsafe { &*(it.0 as *const AnyObject) }
}
