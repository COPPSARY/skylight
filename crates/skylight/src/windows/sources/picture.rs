//! Through the imaging parts and the file dialog of Windows.

use crate::i18n::tr;
use super::Pixels;
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR, Interface, Result};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;

/// Prepares a thread for reading pictures, or for showing a dialog.
pub(super) fn ready(dialog: bool) {
    unsafe { let _ = CoInitializeEx(None, if dialog { COINIT_APARTMENTTHREADED } else { COINIT_MULTITHREADED }); }
}

pub(super) fn ask(theme: bool) -> Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let filter_name = HSTRING::from(if theme { tr("Themes") } else { tr("Pictures") });
        let title = HSTRING::from(if theme { tr("Choose a theme") } else { tr("Choose a picture") });
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter_name.as_ptr()),
            pszSpec: if theme { w!("*.skytheme") } else { w!("*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.heic;*.avif") },
        }])?;
        dialog.SetTitle(&title)?;
        chosen(&dialog)
    }
}

pub(super) fn ask_folder() -> Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from(tr("Choose a folder")))?;
        chosen(&dialog)
    }
}

/// Shows it, and waits for what is chosen there.
unsafe fn chosen(dialog: &IFileOpenDialog) -> Result<PathBuf> {
    unsafe {
        dialog.Show(None)?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(name.to_string()?);
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

/// No side of the result is longer than `side`.
pub(super) fn decode(bytes: &[u8], side: u32) -> Result<Pixels> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        // The bytes outlive the stream, which ends here.
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let zoom = (side as f32 / w.max(h).max(1) as f32).min(1.0);
        let fit = |v: u32| ((v as f32 * zoom).round() as u32).max(1);
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, fit(w), fit(h), WICBitmapInterpolationModeFant)?;
        let bgra = wic.CreateFormatConverter()?;
        bgra.Initialize(
            &scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom,
        )?;
        // Phones save photos lying on their side, with a note to turn them.
        let turned = wic.CreateBitmapFlipRotator()?;
        turned.Initialize(&bgra, turn(&frame))?;
        let all: IWICBitmapSource = turned.cast()?;
        let (mut w, mut h) = (0, 0);
        all.GetSize(&mut w, &mut h)?;
        let mut pixels = vec![0; (w * h * 4) as usize];
        all.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok((pixels, (w, h)))
    }
}

fn turn(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let note = || -> Result<u16> {
        unsafe {
            let mut value = Default::default();
            frame.GetMetadataQueryReader()?.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value)?;
            u16::try_from(&value)
        }
    };
    match note() {
        Ok(3) => WICBitmapTransformRotate180,
        Ok(6) => WICBitmapTransformRotate90,
        Ok(8) => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}
