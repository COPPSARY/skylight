//! Takes files that are dropped on the dock.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

const FILES: u16 = 15;

fn format() -> FORMATETC {
    FORMATETC { cfFormat: FILES, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() }
}

#[implement(IDropTarget)]
struct Net(AtomicBool, AtomicBool);

impl Net_Impl {
    fn over(&self, at: &POINTL, effect: *mut DROPEFFECT) {
        let may = self.0.load(Relaxed) && crate::with(|d| d.haul(crate::stage::here((at.x, at.y)), self.1.load(Relaxed))).unwrap_or(false);
        // Never "move", as whoever has them would delete them then. An app opens the
        // files, and a folder and the bin take them themselves.
        unsafe { *effect = if may { *effect & (DROPEFFECT_COPY | DROPEFFECT_LINK) } else { DROPEFFECT_NONE } };
    }
}

impl IDropTarget_Impl for Net_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.0.store(data.as_ref().is_some_and(|d| unsafe { d.QueryGetData(&format()) }.is_ok()), Relaxed);
        let files = if self.0.load(Relaxed) { data.as_ref().map(read).unwrap_or_default() } else { vec![] };
        self.1.store(!files.is_empty() && files.iter().all(|f| std::path::Path::new(f).is_dir()), Relaxed);
        self.over(at, effect);
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(at, effect);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        crate::with(|d| d.haul_left());
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.over(at, effect);
        let files = data.as_ref().map(read).unwrap_or_default();
        crate::with(|d| d.dropped(files));
        Ok(())
    }
}

fn read(data: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut medium) = data.GetData(&format()) else { return vec![] };
        let all = HDROP(medium.u.hGlobal.0);
        let files = (0..DragQueryFileW(all, u32::MAX, None)).map(|i| {
            let mut name = vec![0u16; DragQueryFileW(all, i, None) as usize + 1];
            let len = DragQueryFileW(all, i, Some(&mut name)) as usize;
            String::from_utf16_lossy(&name[..len])
        }).collect();
        ReleaseStgMedium(&mut medium);
        files
    }
}

pub fn listen(window: HWND) {
    let net: IDropTarget = Net(Default::default(), Default::default()).into();
    let _ = unsafe { RegisterDragDrop(window, &net) };
}
