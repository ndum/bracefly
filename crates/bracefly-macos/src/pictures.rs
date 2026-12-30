//! Decoding the pictures of a preview with what macOS brings along: Image I/O for
//! those of pixels, and AppKit for drawings. Both draw into a bitmap of their own, on
//! the thread that asks.

use std::ffi::c_void;
use std::ptr::NonNull;

use bracefly_core::pictures::Format;
use bracefly_core::render::GlyphBitmap;
use objc2::AnyThread;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSGraphicsContext, NSImage};
use objc2_core_foundation::{CFData, CFRetained, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGInterpolationQuality, kCGColorSpaceSRGB,
};
use objc2_foundation::NSData;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    /// What reads the pictures in `data`; it belongs to the caller.
    fn CGImageSourceCreateWithData(data: *const CFData, options: *const c_void) -> *mut CFType;
    /// The picture at `index`; it belongs to the caller.
    fn CGImageSourceCreateImageAtIndex(
        source: *const CFType,
        index: usize,
        options: *const c_void,
    ) -> *mut CGImage;
}

/// The picture in `bytes`, a file of the kind `format`, at `size`, as
/// [`bracefly_core::pictures::Decoder`] wants it.
pub(crate) fn decode(
    bytes: &[u8],
    format: Format,
    _raw: (u32, u32),
    size: (u32, u32),
) -> Option<Vec<u8>> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let mut pixels = vec![0_u8; 4 * width * height];
    // SAFETY: the name is a constant of Core Graphics.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: the context draws into `pixels`, which holds `height` rows of four bytes
    // a pixel and outlives the context, dropped below.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            4 * width,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    let whole = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(f64::from(size.0), f64::from(size.1)),
    );
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    let is_drawn = autoreleasepool(|_| {
        if format == Format::Svg {
            draw_drawing(bytes, &context, whole)
        } else {
            draw_picture(bytes, &context, whole)
        }
    });
    drop(context);
    is_drawn?;
    GlyphBitmap::make_straight(&mut pixels);
    Some(pixels)
}

/// Draws the first picture in `bytes` into `whole` of `context`.
fn draw_picture(bytes: &[u8], context: &CGContext, whole: CGRect) -> Option<()> {
    let data = CFData::from_bytes(bytes);
    // SAFETY: the data outlives the call, no options are given, and what comes back
    // belongs to this function.
    let source = unsafe {
        let source = CGImageSourceCreateWithData(&raw const *data, std::ptr::null());
        CFRetained::from_raw(NonNull::new(source)?)
    };
    // SAFETY: the same for the picture that the source has first.
    let image = unsafe {
        let image = CGImageSourceCreateImageAtIndex(&raw const *source, 0, std::ptr::null());
        CFRetained::from_raw(NonNull::new(image)?)
    };
    CGContext::draw_image(Some(context), whole, Some(&image));
    Some(())
}

/// Draws the drawing in `bytes` into `whole` of `context`.
fn draw_drawing(bytes: &[u8], context: &CGContext, whole: CGRect) -> Option<()> {
    let data = NSData::with_bytes(bytes);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    let own = NSGraphicsContext::graphicsContextWithCGContext_flipped(context, false);
    // The context is that of this thread alone.
    let before = NSGraphicsContext::currentContext();
    NSGraphicsContext::setCurrentContext(Some(&own));
    image.drawInRect(whole);
    NSGraphicsContext::setCurrentContext(before.as_deref());
    Some(())
}
