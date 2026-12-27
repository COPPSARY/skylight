//! Takes something out of the island and into another app.

use crate::i18n::tr;
use crate::sources::clips::os::{block, formats, free, named};
use crate::sources::clips::What;
use crate::sources::shelf::Thing;
use crate::sources::{post, Event};
use std::cell::RefCell;
use std::ffi::c_void;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{IDataObject, FORMATETC, STGMEDIUM, STGMEDIUM_0};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::SHCreateDataObject;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Sent to the input window, as dragging lasts until the button is let go and
/// the island has to go on meanwhile.
pub const WM_DRAG: u32 = WM_APP + 2;

/// All that is ever allowed. With a move, the app it is dropped on could take
/// the file away from where it was.
pub const COPY: u32 = 1;

#[link(name = "ole32")]
unsafe extern "system" {
    fn OleInitialize(reserved: *mut c_void) -> i32;
    fn OleUninitialize();
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHDoDragDrop(window: *mut c_void, data: *mut c_void, source: *mut c_void, allowed: u32, done: *mut u32) -> i32;
}

/// What is dragged.
enum Load {
    What(What),
    Things(Vec<Thing>),
}

thread_local!(static LOAD: RefCell<Option<Load>> = const { RefCell::new(None) });

/// Starts to drag it, with the button held down. `Event::Dropped` tells when
/// it is over. False if it cannot be.
pub fn start(window: HWND, what: &What) -> bool {
    begin(window, Load::What(what.clone()))
}

/// The same for what is on the shelf.
pub fn start_things(window: HWND, things: Vec<Thing>) -> bool {
    begin(window, Load::Things(things))
}

fn begin(window: HWND, load: Load) -> bool {
    LOAD.set(Some(load));
    unsafe { PostMessageW(Some(window), WM_DRAG, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Drags what was started, until it is dropped. Nothing of the island may be
/// in use, as its windows go on hearing of everything meanwhile.
pub fn run(window: HWND) {
    if let Some(load) = LOAD.take() {
        unsafe {
            let ready = OleInitialize(std::ptr::null_mut()) >= 0;
            let data = match &load {
                Load::What(what) => object(what),
                Load::Things(things) => crate::catch::offer(things),
            };
            if let Ok(data) = data {
                let _ = ReleaseCapture();
                let mut done = 0;
                // Windows draws it and follows the keys by itself. Never a move,
                // so a file always stays where it was.
                crate::catch::aside(|| SHDoDragDrop(window.0, data.as_raw(), std::ptr::null_mut(), COPY, &mut done));
            }
            if ready {
                OleUninitialize();
            }
        }
    }
    post(Event::Dropped);
}

/// It in every way another app may want it.
fn object(what: &What) -> Result<IDataObject> {
    let object: IDataObject = unsafe { SHCreateDataObject(None, None, None::<&IDataObject>)? };
    for (format, bytes) in formats(what) {
        set(&object, format, -1, &bytes)?;
    }
    match what {
        What::Text(_) => {
            if let Some(link) = what.link() {
                let wide: Vec<u8> = link.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                set(&object, named(w!("UniformResourceLocatorW")), -1, &wide)?;
            }
        }
        // For a folder it is a file, which is only written where it lands.
        What::Picture(png) => {
            let name = format!("{}.png", tr("Picture"));
            set(&object, named(w!("FileGroupDescriptorW")), -1, &file(&name, png.len() as u32))?;
            set(&object, named(w!("FileContents")), 0, png)?;
        }
    }
    Ok(object)
}

fn kind(format: u32, index: i32) -> FORMATETC {
    const CONTENT: u32 = 1;
    const MEMORY: u32 = 1;
    FORMATETC { cfFormat: format as u16, ptd: std::ptr::null_mut(), dwAspect: CONTENT, lindex: index, tymed: MEMORY }
}

pub fn set(object: &IDataObject, format: u32, index: i32, bytes: &[u8]) -> Result<()> {
    let block = block(bytes);
    if block.0.is_null() {
        return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
    }
    let kind = kind(format, index);
    let medium = STGMEDIUM { tymed: kind.tymed, u: STGMEDIUM_0 { hGlobal: block }, pUnkForRelease: Default::default() };
    // It belongs to the object if that worked.
    unsafe { object.SetData(&kind, &medium, true) }.inspect_err(|_| free(block))
}

/// A list of one file, as FILEGROUPDESCRIPTORW has it.
pub fn file(name: &str, size: u32) -> Vec<u8> {
    const UNICODE: u32 = 0x8000_0000;
    const HAS_SIZE: u32 = 0x40;
    let mut all = vec![0; 4 + 592];
    all[..4].copy_from_slice(&1u32.to_le_bytes());
    all[4..8].copy_from_slice(&(UNICODE | HAS_SIZE).to_le_bytes());
    all[72..76].copy_from_slice(&size.to_le_bytes());
    // The last one stays zero, as the end of the name.
    for (to, unit) in all[76..].as_chunks_mut::<2>().0.iter_mut().take(259).zip(name.encode_utf16()) {
        *to = unit.to_le_bytes();
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::clips::os::read;

    fn get(object: &IDataObject, format: u32, index: i32) -> Option<Vec<u8>> {
        unsafe { read(object.GetData(&kind(format, index)).ok()?.u.hGlobal, usize::MAX) }
    }

    fn ready() {
        unsafe { OleInitialize(std::ptr::null_mut()) };
    }

    const TEXT: u32 = 13;

    #[test]
    fn a_text_is_offered_and_a_link_as_one_too() {
        ready();
        let link = object(&What::Text("https://example.com/a".into())).unwrap();
        let wide: Vec<u8> = "https://example.com/a\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(get(&link, TEXT, -1).unwrap()[..wide.len()], wide);
        assert_eq!(get(&link, named(w!("UniformResourceLocatorW")), -1).unwrap()[..wide.len()], wide);
        let text = object(&What::Text("hello".into())).unwrap();
        assert!(get(&text, TEXT, -1).is_some());
        assert_eq!(get(&text, named(w!("UniformResourceLocatorW")), -1), None);
    }

    #[test]
    fn a_picture_is_a_file_too() {
        ready();
        crate::sources::picture::prepare();
        let logo = include_bytes!("../../../../examples/plugins/hello/logo.png");
        let picture = object(&What::Picture(logo[..].into())).unwrap();
        assert_eq!(get(&picture, named(w!("PNG")), -1).unwrap()[..logo.len()], logo[..]);
        assert_eq!(get(&picture, named(w!("FileContents")), 0).unwrap()[..logo.len()], logo[..]);
        assert!(get(&picture, 8, -1).is_some());
        let list = get(&picture, named(w!("FileGroupDescriptorW")), -1).unwrap();
        assert_eq!((list[0], &list[72..76]), (1, &(logo.len() as u32).to_le_bytes()[..]));
        assert_eq!(list[76..80], [b'P', 0, b'i', 0]);
    }
}
