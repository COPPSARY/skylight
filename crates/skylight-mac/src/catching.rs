//! Tells when something is dragged in any app, and takes what is dropped on a
//! window.

use crate::board::{self, Board, FILE, LINK, PNG, TEXT};
use crate::host::{self, Object};
use crate::win32::HWND;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub enum Moment<'a> {
    /// The button went down in another app, moved while down, and was let go.
    Pressed,
    Moved,
    Released,
    /// Something is above the window. True if it can be taken.
    Entered(&'a Board),
    Left,
    /// It was dropped there. True if it was taken.
    Dropped(&'a Board),
}

type Hear = Rc<dyn Fn(Moment) -> bool>;

struct Net {
    window: HWND,
    hear: Hear,
    monitor: Option<Object>,
    timer: Option<Object>,
}

thread_local!(static NET: RefCell<Option<Net>> = const { RefCell::new(None) });

/// Starts to tell. `beat` is called twice a second, if there is one.
pub fn start(window: HWND, hear: impl Fn(Moment) -> bool + 'static, beat: Option<fn()>) {
    stop();
    let hear: Hear = Rc::new(hear);
    let monitor = watch(hear.clone());
    if let Some(view) = host::view_of(window) {
        unsafe {
            let kinds: Object = msg_send![class!(NSMutableArray), array];
            for kind in [FILE, LINK, TEXT, PNG, "public.tiff"] {
                let _: () = msg_send![&*kinds, addObject: &*NSString::from_str(kind)];
            }
            let promised: Object = msg_send![class!(NSFilePromiseReceiver), readableDraggedTypes];
            let _: () = msg_send![&*kinds, addObjectsFromArray: &*promised];
            let _: () = msg_send![&*view, registerForDraggedTypes: &*kinds];
        }
    }
    let timer = beat.map(|beat| host::repeat(0.5, beat));
    NET.set(Some(Net { window, hear, monitor, timer }));
}

pub fn stop() {
    let Some(net) = NET.take() else { return };
    if let Some(timer) = &net.timer {
        host::stop(timer);
    }
    unsafe {
        if let Some(monitor) = &net.monitor {
            let _: () = msg_send![class!(NSEvent), removeMonitor: &**monitor];
        }
        if let Some(view) = host::view_of(net.window) {
            let _: () = msg_send![&*view, unregisterDraggedTypes];
        }
    }
}

/// Follows the button in other apps. That needs no permission, unlike the keys.
fn watch(hear: Hear) -> Option<Object> {
    const DOWN: usize = 1;
    const UP: usize = 2;
    const DRAGGED: usize = 6;
    let block = RcBlock::new(move |event: *mut AnyObject| {
        let Some(event) = (unsafe { event.as_ref() }) else { return };
        let kind: usize = unsafe { msg_send![event, type] };
        hear(match kind {
            DOWN => Moment::Pressed,
            UP => Moment::Released,
            _ => Moment::Moved,
        });
    });
    let mask: u64 = 1 << DOWN | 1 << UP | 1 << DRAGGED;
    unsafe { msg_send![class!(NSEvent), addGlobalMonitorForEventsMatchingMask: mask, handler: &*block] }
}

fn tell(moment: Moment) -> bool {
    // It may stop or start this again.
    let hear = NET.with_borrow(|n| n.as_ref().map(|n| n.hear.clone()));
    hear.is_some_and(|hear| hear(moment))
}

unsafe fn board_of(drag: &AnyObject) -> Board {
    Board::of(unsafe { msg_send![drag, draggingPasteboard] })
}

const NONE: usize = 0;

/// Never a move, or the app it came from could delete the file.
unsafe fn answer(drag: &AnyObject) -> usize {
    const COPY: usize = 1;
    const LINKED: usize = 2;
    const GENERIC: usize = 4;
    let offered: usize = unsafe { msg_send![drag, draggingSourceOperationMask] };
    [COPY, LINKED, GENERIC].into_iter().find(|o| offered & o != 0).unwrap_or(NONE)
}

/// The island itself is what drags.
unsafe fn own(drag: &AnyObject) -> bool {
    let source: Option<Object> = unsafe { msg_send![drag, draggingSource] };
    source.is_some()
}

extern "C-unwind" fn entered(_: &AnyObject, _: Sel, drag: &AnyObject) -> usize {
    unsafe {
        if own(drag) || answer(drag) == NONE || !tell(Moment::Entered(&board_of(drag))) {
            return NONE;
        }
        answer(drag)
    }
}

extern "C-unwind" fn left(_: &AnyObject, _: Sel, _: *mut AnyObject) {
    tell(Moment::Left);
}

extern "C-unwind" fn ready(_: &AnyObject, _: Sel, _: &AnyObject) -> Bool {
    Bool::YES
}

extern "C-unwind" fn dropped(_: &AnyObject, _: Sel, drag: &AnyObject) -> Bool {
    unsafe { Bool::new(!own(drag) && tell(Moment::Dropped(&board_of(drag)))) }
}

/// Lets a class of views take what is dropped. Only one that has registered for
/// it is ever asked.
pub(crate) unsafe fn teach(b: &mut ClassBuilder) {
    unsafe {
        b.add_method(sel!(draggingEntered:), entered as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(draggingExited:), left as extern "C-unwind" fn(_, _, _));
        b.add_method(sel!(prepareForDragOperation:), ready as extern "C-unwind" fn(_, _, _) -> _);
        b.add_method(sel!(performDragOperation:), dropped as extern "C-unwind" fn(_, _, _) -> _);
    }
}

/// Whether there are files on it that only another app has so far.
pub fn promises(kinds: &[String]) -> bool {
    kinds.iter().any(|k| k.contains("promised-file") || k.contains("NSFilePromise"))
}

/// Has those files written into `folder`. `done` is called with each one, on
/// another thread, or with None if that went wrong. False if there are none.
pub fn receive(board: &Board, folder: &Path, done: fn(Option<PathBuf>)) -> bool {
    let Some(folder) = board::url_of(folder) else { return false };
    unsafe {
        let class: *const AnyClass = class!(NSFilePromiseReceiver);
        let classes: Object = msg_send![class!(NSArray), arrayWithObject: &*class.cast::<AnyObject>()];
        let none = std::ptr::null::<AnyObject>();
        let all: Option<Object> = msg_send![board.object(), readObjectsForClasses: &*classes, options: none];
        let Some(all) = all else { return false };
        let count: usize = msg_send![&*all, count];
        let options: Object = msg_send![class!(NSDictionary), dictionary];
        for i in 0..count {
            let one: Object = msg_send![&*all, objectAtIndex: i];
            // It is held until the last file is there.
            let queue: Object = msg_send![class!(NSOperationQueue), new];
            let keep = SendQueue(queue.clone());
            let told = RcBlock::new(move |url: *mut AnyObject, trouble: *mut AnyObject| {
                let _held = &keep;
                let path = url.as_ref().filter(|_| trouble.is_null()).and_then(|url| {
                    let path: Option<Retained<NSString>> = msg_send![url, path];
                    path.map(|p| PathBuf::from(p.to_string()))
                });
                done(path);
            });
            let _: () = msg_send![
                &*one, receivePromisedFilesAtDestination: &*folder, options: &*options, operationQueue: &*queue, reader: &*told
            ];
        }
        count > 0
    }
}

/// Only held, and never used from the other thread.
struct SendQueue(#[allow(dead_code)] Object);
unsafe impl Send for SendQueue {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_on_a_board_and_come_back() {
        let board = Board::unique();
        board.clear();
        // macOS takes a letter apart from its accent, which is the same file.
        let all = [PathBuf::from("/etc/hosts"), PathBuf::from("/tmp/a be\u{301}#.txt")];
        board.add_files(&all);
        assert_eq!(board.files(), all);
        assert!(board.kinds().iter().any(|k| k == FILE) && !promises(&board.kinds()));
        // Nothing is promised by those.
        assert!(!receive(&board, Path::new("/tmp"), |_| {}));
    }

    #[test]
    fn it_starts_and_stops() {
        let mark = || {};
        start(HWND::default(), |_| true, Some(mark));
        assert!(tell(Moment::Left));
        stop();
        assert!(!tell(Moment::Left));
    }
}
