//! Core Graphics and Image I/O: bitmaps to draw into, and pictures out of files.

use std::ffi::c_void;

use super::*;

things! {
    CGColorSpace;
    CGContext;
    CGImage;
    CGImageSource;
}

numbers! {
    CGImageAlphaInfo(u32) {
        None = 0,
        PremultipliedLast = 1,
    }
    CGInterpolationQuality(i32) {
        High = 3,
    }
}

#[cfg_attr(target_os = "macos", link(name = "CoreGraphics", kind = "framework"))]
unsafe extern "C-unwind" {
    pub(crate) safe static kCGColorSpaceSRGB: &'static CFString;

    pub(crate) fn CGBitmapContextCreate(
        pixels: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: Option<&CGColorSpace>,
        info: u32,
    ) -> Option<Retained<CGContext>>;

    pub(crate) safe fn CGColorSpaceCreateDeviceGray() -> Option<Retained<CGColorSpace>>;
    pub(crate) safe fn CGColorSpaceCreateWithName(
        name: &CFString,
    ) -> Option<Retained<CGColorSpace>>;

    pub(crate) safe fn CGContextDrawImage(context: &CGContext, place: CGRect, image: &CGImage);
    pub(crate) safe fn CGContextScaleCTM(context: &CGContext, x: f64, y: f64);
    pub(crate) safe fn CGContextSetAllowsFontSmoothing(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetAllowsFontSubpixelPositioning(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetAllowsFontSubpixelQuantization(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetGrayFillColor(context: &CGContext, gray: f64, alpha: f64);
    pub(crate) safe fn CGContextSetInterpolationQuality(
        context: &CGContext,
        quality: CGInterpolationQuality,
    );
    pub(crate) safe fn CGContextSetShouldAntialias(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetShouldSmoothFonts(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetShouldSubpixelPositionFonts(context: &CGContext, yes: bool);
    pub(crate) safe fn CGContextSetShouldSubpixelQuantizeFonts(context: &CGContext, yes: bool);
}

#[cfg_attr(target_os = "macos", link(name = "ImageIO", kind = "framework"))]
unsafe extern "C-unwind" {
    /// What reads the pictures in `data`.
    pub(crate) safe fn CGImageSourceCreateWithData(
        data: &CFData,
        options: Option<&CFDictionary<CFString, CFType>>,
    ) -> Option<Retained<CGImageSource>>;
    /// The picture at `index`.
    pub(crate) safe fn CGImageSourceCreateImageAtIndex(
        source: &CGImageSource,
        index: usize,
        options: Option<&CFDictionary<CFString, CFType>>,
    ) -> Option<Retained<CGImage>>;
}
