//! Takes something out of a window and into another app.

use crate::board::{self, PNG, TEXT};
use crate::cf::{CGPoint, CGRect, CGSize};
use crate::host::{self, Object};
use crate::win32::HWND;
use block2::Block;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::path::Path;
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

pub enum What<'a> {
    /// A text, and the link that it is.
    Text(&'a str, Option<&'a str>),
    /// A PNG, and what its file is to be called.
    Picture(&'a [u8], &'a str),
    File(&'a Path),
}

static DONE: OnceLock<fn()> = OnceLock::new();

/// Side of what is shown under the pointer, at most.
const SIDE: f64 = 96.0;
/// How long the icons of files may take, and how many of them can be told apart.
const ICONS: Duration = Duration::from_millis(150);
const APART: usize = 5;

/// Drags it from where the pointer is, with the button held down. `done` is
/// called when it is over. False if it cannot be.
pub fn start(window: HWND, what: What, done: fn()) -> bool {
    start_all(window, vec![what], done)
}

/// The same for several things at once.
pub fn start_all(window: HWND, all: Vec<What>, done: fn()) -> bool {
    let _ = DONE.set(done);
    let Some((view, event)) = host::pressed_view(window) else { return false };
    unsafe {
        let files = all.iter().filter_map(|w| if let What::File(path) = w { path.to_str().map(String::from) } else { None });
        let mut icons = icons(files.take(APART).collect()).into_iter();
        let items: Object = msg_send![class!(NSMutableArray), array];
        for (i, what) in all.into_iter().enumerate() {
            let (writer, image) = match what {
                What::Text(text, link) => (text_writer(text, link), symbol(if link.is_some() { "link" } else { "doc.plaintext" })),
                What::Picture(png, name) => (promise(png, name), picture(png)),
                What::File(path) => match board::url_of(path) {
                    Some(url) => (url, icons.next().or_else(|| symbol("doc.fill"))),
                    None => continue,
                },
            };
            let item: Allocated<AnyObject> = msg_send![class!(NSDraggingItem), alloc];
            let item: Object = msg_send![item, initWithPasteboardWriter: &*writer];
            let at = host::within(&view, &event);
            let size = image.as_ref().map_or(CGSize { width: 32.0, height: 32.0 }, |i| {
                let size: CGSize = msg_send![&**i, size];
                fit(size)
            });
            // A little apart, so that it can be seen that there are several.
            let off = i.min(APART - 1) as f64 * 5.0;
            let origin = CGPoint { x: at.x - size.width / 2.0 + off, y: at.y - size.height / 2.0 + off };
            let shown = image.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
            let _: () = msg_send![&*item, setDraggingFrame: CGRect { origin, size }, contents: shown];
            let _: () = msg_send![&*items, addObject: &*item];
        }
        let count: usize = msg_send![&*items, count];
        if count == 0 {
            return false;
        }
        let session: Option<Object> = msg_send![&*view, beginDraggingSessionWithItems: &*items, event: &*event, source: &*view];
        session.is_some()
    }
}

/// The same shape, no larger than is good under the pointer.
fn fit(size: CGSize) -> CGSize {
    let by = (SIDE / size.width.max(size.height).max(1.0)).min(1.0);
    CGSize { width: (size.width * by).max(1.0), height: (size.height * by).max(1.0) }
}

unsafe fn text_writer(text: &str, link: Option<&str>) -> Object {
    unsafe {
        let item: Object = msg_send![class!(NSPasteboardItem), new];
        for (kind, text) in link.map(|l| ("public.url", l)).into_iter().chain([(TEXT, text)]) {
            let _: Bool = msg_send![&*item, setString: &*NSString::from_str(text), forType: &*NSString::from_str(kind)];
        }
        item
    }
}

unsafe fn picture(png: &[u8]) -> Option<Object> {
    unsafe {
        let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![image, initWithData: board::object(&board::data(png))]
    }
}

/// An image that nobody else has yet.
struct Fresh(Object);
unsafe impl Send for Fresh {}

/// The icons of these files, or none at all if macOS takes too long to find
/// them. A drag has to begin while the button is held.
fn icons(files: Vec<String>) -> Vec<Object> {
    let (give, take) = mpsc::channel();
    std::thread::spawn(move || {
        objc2::rc::autoreleasepool(|_| {
            let icon = |path: &String| unsafe {
                let workspace: Object = msg_send![class!(NSWorkspace), sharedWorkspace];
                Fresh(msg_send![&*workspace, iconForFile: &*NSString::from_str(path)])
            };
            _ = give.send(files.iter().map(icon).collect::<Vec<_>>());
        })
    });
    let all = take.recv_timeout(ICONS).unwrap_or_default();
    all.into_iter().map(|i| i.0).collect()
}

unsafe fn symbol(name: &str) -> Option<Object> {
    let none = std::ptr::null::<AnyObject>();
    unsafe { msg_send![class!(NSImage), imageWithSystemSymbolName: &*NSString::from_str(name), accessibilityDescription: none] }
}

// A file that is only written where it is dropped. Apps that take pictures get
// it without one.

/// A promise keeps the bytes and the name of the file in here, in that order.
unsafe fn carried(promise: &AnyObject, index: usize) -> Option<Object> {
    unsafe {
        let both: Option<Object> = msg_send![promise, userInfo];
        let both = both?;
        Some(msg_send![&*both, objectAtIndex: index])
    }
}

unsafe fn promise(png: &[u8], name: &str) -> Object {
    unsafe {
        let class = promise_class();
        let promise: Allocated<AnyObject> = msg_send![class, alloc];
        let promise: Object = msg_send![promise, initWithFileType: &*NSString::from_str(PNG), delegate: keeper()];
        let both: Object = msg_send![class!(NSMutableArray), array];
        let _: () = msg_send![&*both, addObject: board::object(&board::data(png))];
        let _: () = msg_send![&*both, addObject: &*NSString::from_str(name)];
        let _: () = msg_send![&*promise, setUserInfo: &*both];
        promise
    }
}

fn is_png(kind: &AnyObject) -> bool {
    let same: Bool = unsafe { msg_send![kind, isEqual: &*NSString::from_str(PNG)] };
    same.as_bool()
}

extern "C-unwind" fn kinds(me: &AnyObject, _: Sel, to: &AnyObject) -> *mut AnyObject {
    unsafe {
        let promised: Object = msg_send![super(me, class!(NSFilePromiseProvider)), writableTypesForPasteboard: to];
        let all: Object = msg_send![&*promised, arrayByAddingObject: &*NSString::from_str(PNG)];
        Retained::autorelease_ptr(all)
    }
}

extern "C-unwind" fn options(me: &AnyObject, _: Sel, kind: &AnyObject, to: &AnyObject) -> usize {
    if is_png(kind) {
        return 0;
    }
    unsafe { msg_send![super(me, class!(NSFilePromiseProvider)), writingOptionsForType: kind, pasteboard: to] }
}

extern "C-unwind" fn contents(me: &AnyObject, _: Sel, kind: &AnyObject) -> *mut AnyObject {
    unsafe {
        let it: Option<Object> = if is_png(kind) {
            carried(me, 0)
        } else {
            msg_send![super(me, class!(NSFilePromiseProvider)), pasteboardPropertyListForType: kind]
        };
        it.map_or(std::ptr::null_mut(), Retained::autorelease_ptr)
    }
}

fn promise_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    host::class_of(&CLASS, c"SkylightPromise", class!(NSFilePromiseProvider), |b| unsafe {
        b.add_method(sel!(writableTypesForPasteboard:), kinds as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(writingOptionsForType:pasteboard:), options as extern "C-unwind" fn(_, _, _, _) -> _);
        b.add_method(sel!(pasteboardPropertyListForType:), contents as extern "C-unwind" fn(_, _, _) -> _);
    })
}

extern "C-unwind" fn file_name(_: &AnyObject, _: Sel, promise: &AnyObject, _: &AnyObject) -> *mut AnyObject {
    unsafe { carried(promise, 1) }.map_or(std::ptr::null_mut(), Retained::autorelease_ptr)
}

extern "C-unwind" fn write(_: &AnyObject, _: Sel, promise: &AnyObject, to: &AnyObject, told: &Block<dyn Fn(*mut AnyObject)>) {
    unsafe {
        let mut trouble: *mut AnyObject = std::ptr::null_mut();
        if let Some(png) = carried(promise, 0) {
            let _: Bool = msg_send![&*png, writeToURL: to, options: 1usize, error: &mut trouble];
        }
        told.call((trouble,));
    }
}

/// Answers for the promises. There is one, for good, as they do not hold it.
fn keeper() -> &'static AnyObject {
    static KEEPER: OnceLock<usize> = OnceLock::new();
    let at = *KEEPER.get_or_init(|| {
        let made: Object = unsafe { msg_send![keeper_class(), new] };
        Retained::into_raw(made) as usize
    });
    unsafe { &*(at as *const AnyObject) }
}

fn keeper_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    host::class_of(&CLASS, c"SkylightPromiseKeeper", class!(NSObject), |b| unsafe {
        b.add_method(sel!(filePromiseProvider:fileNameForType:), file_name as extern "C-unwind" fn(_, _, _, _) -> _);
        b.add_method(
            sel!(filePromiseProvider:writePromiseToURL:completionHandler:),
            write as extern "C-unwind" fn(_, _, _, _, _),
        );
    })
}

// The view that it is dragged from.

extern "C-unwind" fn allowed(_: &AnyObject, _: Sel, _: &AnyObject, _: isize) -> usize {
    const COPY: usize = 1;
    COPY
}

extern "C-unwind" fn ended(_: &AnyObject, _: Sel, _: &AnyObject, _: CGPoint, _: usize) {
    if let Some(done) = DONE.get() {
        done();
    }
}

/// Lets a class of views be dragged from.
pub(crate) unsafe fn teach(b: &mut ClassBuilder) {
    if let Some(source) = AnyProtocol::get(c"NSDraggingSource") {
        b.add_protocol(source);
    }
    unsafe {
        b.add_method(
            sel!(draggingSession:sourceOperationMaskForDraggingContext:),
            allowed as extern "C-unwind" fn(_, _, _, _) -> _,
        );
        b.add_method(sel!(draggingSession:endedAtPoint:operation:), ended as extern "C-unwind" fn(_, _, _, _, _));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;

    unsafe fn offer(writer: &AnyObject) -> Board {
        let board = Board::unique();
        board.clear();
        unsafe {
            let all: Object = msg_send![class!(NSArray), arrayWithObject: writer];
            let done: Bool = msg_send![board.object(), writeObjects: &*all];
            assert!(done.as_bool());
        }
        board
    }

    #[test]
    fn a_link_is_a_text_too() {
        unsafe {
            let board = offer(&text_writer("https://example.com", Some("https://example.com")));
            assert_eq!(board.text().as_deref(), Some("https://example.com"));
            assert!(board.kinds().iter().any(|k| k == "public.url"));
            let board = offer(&text_writer("hello", None));
            assert_eq!(board.text().as_deref(), Some("hello"));
            assert!(!board.kinds().iter().any(|k| k == "public.url"));
        }
    }

    #[test]
    fn a_picture_is_one_and_promises_a_file() {
        let png = include_bytes!("../../../examples/plugins/hello/logo.png");
        unsafe {
            let promise = promise(png, "Picture.png");
            let board = offer(&promise);
            assert_eq!(board.bytes(PNG).as_deref(), Some(&png[..]));
            assert!(board.kinds().iter().any(|k| k.contains("promise")), "{:?}", board.kinds());
            assert!(picture(png).is_some());
            // Kept, as the app that it is dropped on asks for it.
            let keeper = keeper();
            let name: Retained<NSString> =
                msg_send![keeper, filePromiseProvider: &*promise, fileNameForType: &*NSString::from_str(PNG)];
            assert_eq!(name.to_string(), "Picture.png");
            let path = std::env::temp_dir().join(format!("skylight-promise-{}.png", std::process::id()));
            let to: Object = msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(path.to_str().unwrap())];
            let told = block2::RcBlock::new(|trouble: *mut AnyObject| assert!(trouble.is_null()));
            let _: () = msg_send![keeper, filePromiseProvider: &*promise, writePromiseToURL: &*to, completionHandler: &*told];
            assert_eq!(std::fs::read(&path).unwrap(), png);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn what_is_shown_keeps_its_shape() {
        let size = |width, height| CGSize { width, height };
        assert_eq!(fit(size(960.0, 480.0)), size(96.0, 48.0));
        assert_eq!(fit(size(20.0, 10.0)), size(20.0, 10.0));
        assert_eq!(fit(size(9600.0, 1.0)).height, 1.0);
    }
}
