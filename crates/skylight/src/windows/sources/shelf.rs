//! Pictures of files, as Explorer shows them.

use super::{square, Thumb};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT};

/// Once on each thread that asks for them.
pub fn ready() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// A preview of the file, or its icon.
pub fn thumb(path: &Path, side: u32) -> Option<Thumb> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: side as i32, cy: side as i32 }, SIIGBF_RESIZETOFIT).ok()?;
        let found = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        let (pixels, size) = found?;
        square(pixels, size)
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<(Vec<u8>, (u32, u32))> {
    unsafe {
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) == 0 {
            return None;
        }
        let (w, h) = (about.bmWidth, about.bmHeight.abs());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // From the top down.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut all = vec![0u8; (w * h * 4) as usize];
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, h as u32, Some(all.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        (lines == h).then_some((all, (w as u32, h as u32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_a_square_picture() {
        ready();
        let file = Path::new(&std::env::var_os("WINDIR").unwrap()).join("win.ini");
        let (pixels, side) = thumb(&file, 96).unwrap();
        assert_eq!(pixels.len(), (side * side * 4) as usize);
        assert!(side > 16 && pixels.iter().any(|b| *b != 0));
        assert!(thumb(&file.with_file_name("not there at all"), 96).is_none());
    }
}
