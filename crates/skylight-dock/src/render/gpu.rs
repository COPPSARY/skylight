//! One Direct2D device feeding compositor surfaces.

use std::cell::Cell;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::UI::Composition::*;

pub struct Gpu {
    device: CompositionGraphicsDevice,
    dxgi: IDXGIDevice3,
    drew: Cell<bool>,
}

impl Gpu {
    /// Uses the software rasteriser on purpose. We only draw when content
    /// changes, while the compositor animates on the GPU in its own process.
    /// Loading a hardware driver here costs about 40 MB; this costs about 2.
    pub fn new(compositor: &Compositor) -> Result<Self> {
        unsafe {
            let mut d3d = None;
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice3 = d3d.unwrap().cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let device = compositor
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&d2d)?;
            Ok(Self {
                device,
                dxgi,
                drew: Cell::new(false),
            })
        }
    }

    /// Draws once into a new surface. `size` is in DIPs, `scale` is DPI / 96.
    pub fn surface(
        &self,
        size: (f32, f32),
        scale: f32,
        draw: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
    ) -> Result<CompositionDrawingSurface> {
        self.part((0.0, 0.0), size, scale, draw)
    }

    /// Only the part of a drawing that starts at `from`, so that it takes no more
    /// memory than what is in it.
    pub fn part(
        &self,
        from: (f32, f32),
        size: (f32, f32),
        scale: f32,
        draw: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
    ) -> Result<CompositionDrawingSurface> {
        self.drew.set(true);
        let surface = self.device.CreateDrawingSurface(
            Size {
                Width: (size.0 * scale).ceil(),
                Height: (size.1 * scale).ceil(),
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        unsafe {
            let mut origin = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut origin)?;
            dc.SetDpi(96.0 * scale, 96.0 * scale);
            dc.SetTransform(&Matrix3x2::translation(
                origin.x as f32 / scale - from.0,
                origin.y as f32 / scale - from.1,
            ));
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            // Surfaces are transparent, where subpixel text would fringe.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let drawn = draw(&dc);
            interop.EndDraw()?;
            drawn?;
        }
        Ok(surface)
    }

    /// Surface holding a square premultiplied BGRA image.
    pub fn image(&self, pixels: &[u8], side: u32) -> Result<CompositionDrawingSurface> {
        self.surface((side as f32, side as f32), 1.0, |dc| unsafe {
            dc.DrawBitmap(&bitmap(dc, pixels, (side, side))?, None, 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            Ok(())
        })
    }

    /// The same for an image of any shape.
    pub fn picture(&self, pixels: &[u8], size: (u32, u32)) -> Result<CompositionDrawingSurface> {
        self.surface((size.0 as f32, size.1 as f32), 1.0, |dc| unsafe {
            dc.DrawBitmap(&bitmap(dc, pixels, size)?, None, 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            Ok(())
        })
    }

    /// Hands cached driver memory back. Call after drawing settles.
    pub fn trim(&self) {
        unsafe {
            if let Ok(context) = self.dxgi.cast::<ID3D11Device>().and_then(|d| d.GetImmediateContext()) {
                context.Flush();
            }
            self.dxgi.Trim()
        }
    }
}

unsafe fn bitmap(dc: &ID2D1DeviceContext, pixels: &[u8], (w, h): (u32, u32)) -> Result<ID2D1Bitmap> {
    let format = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let size = D2D_SIZE_U { width: w, height: h };
    unsafe {
        dc.cast::<ID2D1RenderTarget>()?
            .CreateBitmap(size, Some(pixels.as_ptr().cast()), w * 4, &format)
    }
}
