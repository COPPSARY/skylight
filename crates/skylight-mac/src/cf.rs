//! The C interfaces of Core Foundation, Core Graphics, Core Text and Image I/O
//! that are used here and by the Mac sources of the app.

use objc2::encode::{Encode, Encoding, RefEncode};
use std::ffi::c_void;

pub type CFTypeRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFDataRef = *const c_void;
pub type CFArrayRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
pub type CFNumberRef = *const c_void;
pub type CTFontRef = *const c_void;
pub type CTFontDescriptorRef = *const c_void;
pub type CTLineRef = *const c_void;
pub type CGColorSpaceRef = *const c_void;
pub type CGContextRef = *const c_void;
pub type CGDataProviderRef = *const c_void;
pub type CGGradientRef = *const c_void;
pub type CGImageSourceRef = *const c_void;

/// Opaque types that Objective-C methods take, which need their own encodings.
macro_rules! opaque {
    ($name:ident) => {
        #[repr(C)]
        pub struct $name {
            _none: [u8; 0],
        }
        unsafe impl RefEncode for $name {
            const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct(stringify!($name), &[]));
        }
    };
}
opaque!(CGColor);
opaque!(CGPath);
opaque!(CGImage);

pub type CGColorRef = *const CGColor;
pub type CGPathRef = *const CGPath;
pub type CGImageRef = *const CGImage;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]);
}
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
}
unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}
unsafe impl RefEncode for CGRect {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CGAffineTransform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

pub const IDENTITY: CGAffineTransform = CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

unsafe impl Encode for CGAffineTransform {
    const ENCODING: Encoding = Encoding::Struct(
        "CGAffineTransform",
        &[Encoding::Double, Encoding::Double, Encoding::Double, Encoding::Double, Encoding::Double, Encoding::Double],
    );
}

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> CGRect {
    CGRect { origin: CGPoint { x, y }, size: CGSize { width, height } }
}

/// Premultiplied BGRA, the layout the island's pictures have everywhere.
pub const BGRA: u32 = 2 /* premultiplied first */ | (2 << 12) /* 32 bits, little endian */;
pub const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFRelease(it: CFTypeRef);
    pub fn CFRetain(it: CFTypeRef) -> CFTypeRef;
    pub fn CFStringCreateWithBytes(alloc: CFTypeRef, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFStringRef;
    pub fn CFStringGetCString(s: CFStringRef, buffer: *mut u8, size: isize, encoding: u32) -> u8;
    pub fn CFStringGetLength(s: CFStringRef) -> isize;
    pub fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: isize) -> CFDataRef;
    pub fn CFDataCreateMutable(alloc: CFTypeRef, most: isize) -> CFTypeRef;
    pub fn CFDataGetBytePtr(d: CFDataRef) -> *const u8;
    pub fn CFDataGetLength(d: CFDataRef) -> isize;
    pub fn CFArrayGetCount(a: CFArrayRef) -> isize;
    pub fn CFArrayGetValueAtIndex(a: CFArrayRef, i: isize) -> CFTypeRef;
    pub fn CFArrayCreate(alloc: CFTypeRef, values: *const CFTypeRef, count: isize, callbacks: *const c_void) -> CFArrayRef;
    pub fn CFDictionaryCreate(
        alloc: CFTypeRef, keys: *const CFTypeRef, values: *const CFTypeRef, count: isize,
        key_callbacks: *const c_void, value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    pub fn CFDictionaryGetValue(d: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    pub fn CFNumberCreate(alloc: CFTypeRef, kind: isize, value: *const c_void) -> CFNumberRef;
    pub fn CFNumberGetValue(n: CFNumberRef, kind: isize, value: *mut c_void) -> u8;
    pub static kCFTypeDictionaryKeyCallBacks: c_void;
    pub static kCFTypeDictionaryValueCallBacks: c_void;
    pub static kCFTypeArrayCallBacks: c_void;
    pub static kCFBooleanTrue: CFTypeRef;
}

pub const NUMBER_I32: isize = 3;
pub const NUMBER_I64: isize = 4;
pub const NUMBER_F64: isize = 6;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
    pub fn CGColorSpaceCreateWithName(name: CFStringRef) -> CGColorSpaceRef;
    pub static kCGColorSpaceSRGB: CFStringRef;
    pub fn CGColorCreate(space: CGColorSpaceRef, parts: *const f64) -> CGColorRef;
    pub fn CGColorRelease(c: CGColorRef);
    pub fn CGBitmapContextCreate(
        data: *mut c_void, width: usize, height: usize, bits: usize, row: usize, space: CGColorSpaceRef, info: u32,
    ) -> CGContextRef;
    pub fn CGBitmapContextCreateImage(c: CGContextRef) -> CGImageRef;
    pub fn CGContextRelease(c: CGContextRef);
    pub fn CGImageRelease(i: CGImageRef);
    pub fn CGImageRetain(i: CGImageRef) -> CGImageRef;
    pub fn CGImageGetWidth(i: CGImageRef) -> usize;
    pub fn CGImageGetHeight(i: CGImageRef) -> usize;
    pub fn CGDataProviderCreateWithCFData(d: CFDataRef) -> CGDataProviderRef;
    pub fn CGDataProviderRelease(p: CGDataProviderRef);
    pub fn CGImageCreate(
        width: usize, height: usize, bits: usize, pixel: usize, row: usize, space: CGColorSpaceRef, info: u32,
        data: CGDataProviderRef, decode: *const f64, interpolate: bool, intent: i32,
    ) -> CGImageRef;

    pub fn CGContextSaveGState(c: CGContextRef);
    pub fn CGContextRestoreGState(c: CGContextRef);
    pub fn CGContextTranslateCTM(c: CGContextRef, x: f64, y: f64);
    pub fn CGContextScaleCTM(c: CGContextRef, x: f64, y: f64);
    pub fn CGContextConcatCTM(c: CGContextRef, t: CGAffineTransform);
    pub fn CGContextGetCTM(c: CGContextRef) -> CGAffineTransform;
    pub fn CGContextSetRGBFillColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    pub fn CGContextSetRGBStrokeColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    pub fn CGContextSetLineWidth(c: CGContextRef, w: f64);
    pub fn CGContextSetLineCap(c: CGContextRef, cap: i32);
    pub fn CGContextSetLineJoin(c: CGContextRef, join: i32);
    pub fn CGContextClearRect(c: CGContextRef, r: CGRect);
    pub fn CGContextFillRect(c: CGContextRef, r: CGRect);
    pub fn CGContextAddPath(c: CGContextRef, p: CGPathRef);
    pub fn CGContextFillPath(c: CGContextRef);
    pub fn CGContextStrokePath(c: CGContextRef);
    pub fn CGContextClip(c: CGContextRef);
    pub fn CGContextConvertRectToDeviceSpace(c: CGContextRef, r: CGRect) -> CGRect;
    pub fn CGContextConvertRectToUserSpace(c: CGContextRef, r: CGRect) -> CGRect;
    pub fn CGContextClipToRect(c: CGContextRef, r: CGRect);
    pub fn CGContextReplacePathWithStrokedPath(c: CGContextRef);
    pub fn CGContextDrawImage(c: CGContextRef, r: CGRect, image: CGImageRef);
    pub fn CGContextSetInterpolationQuality(c: CGContextRef, quality: i32);
    pub fn CGContextSetTextMatrix(c: CGContextRef, t: CGAffineTransform);
    pub fn CGContextSetTextPosition(c: CGContextRef, x: f64, y: f64);
    pub fn CGContextSetShouldSmoothFonts(c: CGContextRef, on: bool);
    pub fn CGContextDrawRadialGradient(
        c: CGContextRef, g: CGGradientRef, start: CGPoint, start_radius: f64, end: CGPoint, end_radius: f64, options: u32,
    );
    pub fn CGGradientCreateWithColorComponents(
        space: CGColorSpaceRef, parts: *const f64, locations: *const f64, count: usize,
    ) -> CGGradientRef;
    pub fn CGGradientRelease(g: CGGradientRef);

    pub fn CGPathCreateMutable() -> CGPathRef;
    pub fn CGPathRelease(p: CGPathRef);
    pub fn CGPathRetain(p: CGPathRef) -> CGPathRef;
    pub fn CGPathMoveToPoint(p: CGPathRef, m: *const CGAffineTransform, x: f64, y: f64);
    pub fn CGPathAddLineToPoint(p: CGPathRef, m: *const CGAffineTransform, x: f64, y: f64);
    pub fn CGPathAddCurveToPoint(p: CGPathRef, m: *const CGAffineTransform, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64);
    pub fn CGPathAddArc(p: CGPathRef, m: *const CGAffineTransform, x: f64, y: f64, radius: f64, from: f64, to: f64, clockwise: bool);
    pub fn CGPathAddRect(p: CGPathRef, m: *const CGAffineTransform, r: CGRect);
    pub fn CGPathAddRoundedRect(p: CGPathRef, m: *const CGAffineTransform, r: CGRect, rx: f64, ry: f64);
    pub fn CGPathAddEllipseInRect(p: CGPathRef, m: *const CGAffineTransform, r: CGRect);
    pub fn CGPathAddPath(p: CGPathRef, m: *const CGAffineTransform, other: CGPathRef);
    pub fn CGPathCloseSubpath(p: CGPathRef);
    pub fn CGPathCreateCopyByIntersectingPath(p: CGPathRef, other: CGPathRef, even_odd: bool) -> CGPathRef;

    pub fn CGWindowListCopyWindowInfo(options: u32, window: u32) -> CFArrayRef;
    pub fn CGRectMakeWithDictionaryRepresentation(d: CFDictionaryRef, r: *mut CGRect) -> bool;
    pub static kCGWindowBounds: CFStringRef;
    pub static kCGWindowOwnerPID: CFStringRef;
    pub static kCGWindowLayer: CFStringRef;
    pub static kCGWindowAlpha: CFStringRef;
    pub static kCGWindowOwnerName: CFStringRef;
    pub fn CGEventSourceFlagsState(state: i32) -> u64;
    pub fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    pub fn CTFontManagerCreateFontDescriptorFromData(data: CFDataRef) -> CTFontDescriptorRef;
    pub fn CTFontCreateWithFontDescriptor(d: CTFontDescriptorRef, size: f64, m: *const CGAffineTransform) -> CTFontRef;
    pub fn CTFontCreateWithName(name: CFStringRef, size: f64, m: *const CGAffineTransform) -> CTFontRef;
    pub fn CTFontDescriptorCreateWithAttributes(a: CFDictionaryRef) -> CTFontDescriptorRef;
    pub fn CTFontDescriptorCreateCopyWithAttributes(d: CTFontDescriptorRef, a: CFDictionaryRef) -> CTFontDescriptorRef;
    pub fn CTFontCreateCopyWithAttributes(f: CTFontRef, size: f64, m: *const CGAffineTransform, d: CTFontDescriptorRef) -> CTFontRef;
    pub fn CTFontGetAscent(f: CTFontRef) -> f64;
    pub fn CTFontGetDescent(f: CTFontRef) -> f64;
    pub fn CTFontGetLeading(f: CTFontRef) -> f64;
    pub fn CTLineCreateWithAttributedString(s: CFTypeRef) -> CTLineRef;
    pub fn CTLineCreateTruncatedLine(line: CTLineRef, width: f64, kind: u32, token: CTLineRef) -> CTLineRef;
    pub fn CTLineGetTypographicBounds(line: CTLineRef, ascent: *mut f64, descent: *mut f64, leading: *mut f64) -> f64;
    pub fn CTLineGetTrailingWhitespaceWidth(line: CTLineRef) -> f64;
    pub fn CTLineDraw(line: CTLineRef, c: CGContextRef);
    pub fn CTTypesetterCreateWithAttributedString(s: CFTypeRef) -> CFTypeRef;
    pub fn CTTypesetterSuggestLineBreak(t: CFTypeRef, start: isize, width: f64) -> isize;
    pub fn CTTypesetterCreateLine(t: CFTypeRef, range: CFRange) -> CTLineRef;
    pub static kCTFontAttributeName: CFStringRef;
    pub static kCTForegroundColorFromContextAttributeName: CFStringRef;
    pub static kCTFontVariationAttribute: CFStringRef;
    pub static kCTFontCascadeListAttribute: CFStringRef;
    pub static kCTFontFeatureSettingsAttribute: CFStringRef;
    pub static kCTFontFeatureTypeIdentifierKey: CFStringRef;
    pub static kCTFontFeatureSelectorIdentifierKey: CFStringRef;
    pub static kCTFontFamilyNameAttribute: CFStringRef;
    pub static kCTFontTraitsAttribute: CFStringRef;
    pub static kCTFontWeightTrait: CFStringRef;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CFRange {
    pub location: isize,
    pub length: isize,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFAttributedStringCreate(alloc: CFTypeRef, s: CFStringRef, attributes: CFDictionaryRef) -> CFTypeRef;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    pub fn CGImageSourceCreateWithData(data: CFDataRef, options: CFDictionaryRef) -> CGImageSourceRef;
    pub fn CGImageSourceCreateThumbnailAtIndex(s: CGImageSourceRef, i: usize, options: CFDictionaryRef) -> CGImageRef;
    pub fn CGImageSourceGetCount(s: CGImageSourceRef) -> usize;
    pub fn CGImageDestinationCreateWithData(data: CFTypeRef, kind: CFStringRef, count: usize, options: CFDictionaryRef) -> CFTypeRef;
    pub fn CGImageDestinationAddImageFromSource(d: CFTypeRef, s: CGImageSourceRef, i: usize, options: CFDictionaryRef);
    pub fn CGImageDestinationFinalize(d: CFTypeRef) -> bool;
    pub static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
    pub static kCGImageSourceCreateThumbnailWithTransform: CFStringRef;
    pub static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
}

/// Something of Core Foundation that is released when it goes.
pub struct Owned(pub CFTypeRef);

impl Owned {
    /// Takes over a reference that the caller owns. None for a null one.
    pub fn new(it: CFTypeRef) -> Option<Self> {
        // Built only once it is known to be there: dropping releases it.
        (!it.is_null()).then(|| Self(it))
    }
}

impl Clone for Owned {
    fn clone(&self) -> Self {
        Self(unsafe { CFRetain(self.0) })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // Some calls give back nothing, and releasing nothing ends the program.
        if self.0.is_null() {
            return;
        }
        unsafe { CFRelease(self.0) }
    }
}

pub fn string(s: &str) -> Owned {
    let made = unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) };
    Owned(made)
}

/// Reads a CFString or NSString.
pub unsafe fn read_string(s: CFStringRef) -> Option<String> {
    if s.is_null() {
        return None;
    }
    unsafe {
        // Four bytes for each UTF-16 unit is always enough.
        let mut buffer = vec![0u8; CFStringGetLength(s) as usize * 4 + 1];
        if CFStringGetCString(s, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) == 0 {
            return None;
        }
        let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
        buffer.truncate(end);
        String::from_utf8(buffer).ok()
    }
}

pub fn dictionary(pairs: &[(CFTypeRef, CFTypeRef)]) -> Owned {
    let keys: Vec<_> = pairs.iter().map(|p| p.0).collect();
    let values: Vec<_> = pairs.iter().map(|p| p.1).collect();
    let made = unsafe {
        CFDictionaryCreate(
            std::ptr::null(), keys.as_ptr(), values.as_ptr(), pairs.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks,
        )
    };
    Owned(made)
}

pub fn array(items: &[CFTypeRef]) -> Owned {
    let made = unsafe {
        CFArrayCreate(std::ptr::null(), items.as_ptr(), items.len() as isize, &raw const kCFTypeArrayCallBacks)
    };
    Owned(made)
}

pub fn integer(v: i64) -> Owned {
    Owned(unsafe { CFNumberCreate(std::ptr::null(), NUMBER_I64, (&raw const v).cast()) })
}

pub fn float(v: f64) -> Owned {
    Owned(unsafe { CFNumberCreate(std::ptr::null(), NUMBER_F64, (&raw const v).cast()) })
}

pub fn srgb() -> CGColorSpaceRef {
    static SPACE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *SPACE.get_or_init(|| unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) as usize }) as _
}

/// A picture from premultiplied BGRA pixels. The caller releases it.
pub fn image_from_bgra(pixels: &[u8], width: u32, height: u32) -> CGImageRef {
    let row = width as usize * 4;
    if width == 0 || height == 0 || pixels.len() < row * height as usize {
        return std::ptr::null();
    }
    unsafe {
        let data = CFDataCreate(std::ptr::null(), pixels.as_ptr(), (row * height as usize) as isize);
        let image = image_of(data, width, height);
        CFRelease(data);
        image
    }
}

/// The same from pixels already held, which the picture then shares.
unsafe fn image_of(data: CFDataRef, width: u32, height: u32) -> CGImageRef {
    unsafe {
        let provider = CGDataProviderCreateWithCFData(data);
        let row = width as usize * 4;
        let image = CGImageCreate(
            width as usize, height as usize, 8, 32, row, srgb(), BGRA, provider, std::ptr::null(), true, 0,
        );
        CGDataProviderRelease(provider);
        image
    }
}

/// A square picture that is kept to be drawn again, and knows what it was made
/// from. Core Graphics holds on to what it scaled to size for as long as the
/// picture lasts, which saves most of the time it takes to draw one.
pub struct Picture {
    pub image: CGImageRef,
    data: CFDataRef,
    side: u32,
}

impl Picture {
    pub fn square(pixels: &[u8], side: u32) -> Option<Self> {
        let bytes = side as usize * side as usize * 4;
        if side == 0 || pixels.len() < bytes {
            return None;
        }
        unsafe {
            let data = CFDataCreate(std::ptr::null(), pixels.as_ptr(), bytes as isize);
            let made = Self { image: image_of(data, side, side), data, side };
            (!made.image.is_null()).then_some(made)
        }
    }

    /// Bytes the pixels take.
    pub fn bytes(&self) -> usize {
        self.side as usize * self.side as usize * 4
    }

    /// Whether it was made from these.
    pub fn shows(&self, pixels: &[u8], side: u32) -> bool {
        side == self.side
            && pixels.len() >= self.bytes()
            && unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(self.data), self.bytes()) } == &pixels[..self.bytes()]
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            CGImageRelease(self.image);
            CFRelease(self.data);
        }
    }
}

/// Draws into a new square or oblong of premultiplied BGRA pixels. The rows
/// come from the top down, and drawing counts from the bottom left.
pub fn draw_pixels(width: u32, height: u32, draw: impl FnOnce(CGContextRef)) -> Vec<u8> {
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    unsafe {
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(), width as usize, height as usize, 8, width as usize * 4, srgb(), BGRA,
        );
        if !context.is_null() {
            draw(context);
            CGContextRelease(context);
        }
    }
    pixels
}

/// Reads a picture file, turned the right way up, with no side longer than
/// `longest` pixels. The caller releases it.
pub fn load_image(bytes: &[u8], longest: u32) -> CGImageRef {
    unsafe {
        let data = Owned(CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize));
        let Some(source) = Owned::new(CGImageSourceCreateWithData(data.0, std::ptr::null())) else {
            return std::ptr::null();
        };
        let longest = integer(longest as i64);
        let options = dictionary(&[
            (kCGImageSourceCreateThumbnailFromImageAlways, kCFBooleanTrue),
            (kCGImageSourceCreateThumbnailWithTransform, kCFBooleanTrue),
            (kCGImageSourceThumbnailMaxPixelSize, longest.0),
        ]);
        CGImageSourceCreateThumbnailAtIndex(source.0, 0, options.0)
    }
}

/// A picture file as a PNG.
pub fn png(bytes: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let data = Owned::new(CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize))?;
        let source = Owned::new(CGImageSourceCreateWithData(data.0, std::ptr::null()))?;
        if CGImageSourceGetCount(source.0) == 0 {
            return None;
        }
        let to = Owned::new(CFDataCreateMutable(std::ptr::null(), 0))?;
        let made = Owned::new(CGImageDestinationCreateWithData(to.0, string("public.png").0, 1, std::ptr::null()))?;
        CGImageDestinationAddImageFromSource(made.0, source.0, 0, std::ptr::null());
        if !CGImageDestinationFinalize(made.0) {
            return None;
        }
        let (from, long) = (CFDataGetBytePtr(to.0), CFDataGetLength(to.0));
        (!from.is_null() && long > 0).then(|| std::slice::from_raw_parts(from, long as usize).to_vec())
    }
}

/// The picture filling a square of `side` pixels, cropped about its centre.
///
/// # Safety
/// `image` is null or a live picture.
pub unsafe fn cover(image: CGImageRef, side: u32) -> Option<Vec<u8>> {
    if image.is_null() || side == 0 {
        return None;
    }
    let (w, h) = unsafe { (CGImageGetWidth(image) as f64, CGImageGetHeight(image) as f64) };
    let zoom = side as f64 / w.min(h).max(1.0);
    let (w, h) = (w * zoom, h * zoom);
    let side_f = side as f64;
    Some(draw_pixels(side, side, |c| unsafe {
        CGContextSetInterpolationQuality(c, 3);
        CGContextDrawImage(c, rect((side_f - w) / 2.0, (side_f - h) / 2.0, w, h), image);
    }))
}

/// A picture file as a square of `side` pixels.
pub fn square(bytes: &[u8], side: u32) -> Option<Vec<u8>> {
    // Enough for the short side of a very wide picture.
    let image = load_image(bytes, side.saturating_mul(4));
    let pixels = unsafe { cover(image, side) };
    if !image.is_null() {
        unsafe { CGImageRelease(image) };
    }
    pixels
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_is_not_released() {
        assert!(super::Owned::new(std::ptr::null()).is_none());
        drop(super::Owned(std::ptr::null()));
    }

    #[test]
    fn a_kept_picture_is_only_taken_for_its_own_pixels() {
        let pixels = [7u8; 16];
        let kept = super::Picture::square(&pixels, 2).unwrap();
        assert!(kept.shows(&pixels, 2));
        assert!(!kept.shows(&[8; 16], 2) && !kept.shows(&pixels, 1) && !kept.shows(&pixels[..12], 2));
        assert!(super::Picture::square(&pixels, 3).is_none());
    }
}
