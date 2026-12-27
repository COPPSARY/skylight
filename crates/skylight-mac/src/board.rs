//! The pasteboard, which holds what was copied.

use crate::cf::{self, Owned};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::NSString;

pub const TEXT: &str = "public.utf8-plain-text";
pub const PNG: &str = "public.png";

pub struct Board(Retained<AnyObject>);

impl Board {
    /// The one that every app copies to.
    pub fn general() -> Self {
        Self(unsafe { msg_send![class!(NSPasteboard), generalPasteboard] })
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
