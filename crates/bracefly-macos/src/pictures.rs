//! Decoding the pictures of a preview with what macOS brings along: Image I/O for
//! those of pixels, and AppKit for drawings. Both draw into a bitmap of their own, on
//! the thread that asks.

use crate::apple::{
    CFData, CGBitmapContextCreate, CGColorSpaceCreateWithName, CGContext, CGContextDrawImage,
    CGContextSetInterpolationQuality, CGImageAlphaInfo, CGImageSourceCreateImageAtIndex,
    CGImageSourceCreateWithData, CGInterpolationQuality, CGPoint, CGRect, CGSize, NSData,
    NSGraphicsContext, NSImage, autoreleasepool, kCGColorSpaceSRGB,
};
use bracefly_core::pictures::Format;
use bracefly_core::render::GlyphBitmap;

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
    let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB)?;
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
    CGContextSetInterpolationQuality(&context, CGInterpolationQuality::High);
    let is_drawn = autoreleasepool(|| {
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
    let source = CGImageSourceCreateWithData(&CFData::from_slice(bytes), None)?;
    let image = CGImageSourceCreateImageAtIndex(&source, 0, None)?;
    CGContextDrawImage(context, whole, &image);
    Some(())
}

/// Draws the drawing in `bytes` into `whole` of `context`.
fn draw_drawing(bytes: &[u8], context: &CGContext, whole: CGRect) -> Option<()> {
    let data = NSData::from_slice(bytes);
    let image = NSImage::initWithData(&data)?;
    let own = NSGraphicsContext::graphicsContextWithCGContext_flipped(context, false);
    // The context is that of this thread alone.
    let before = NSGraphicsContext::currentContext();
    NSGraphicsContext::setCurrentContext(Some(&own));
    image.drawInRect(whole);
    NSGraphicsContext::setCurrentContext(before.as_deref());
    Some(())
}
