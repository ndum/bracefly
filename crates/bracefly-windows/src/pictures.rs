//! Decoding the pictures of a preview with what Windows brings along: the Windows
//! Imaging Component for those of pixels, and Direct2D for drawings, of which it
//! knows shapes, colours and gradients, but no letters. Both work on the thread that
//! asks and need no graphics card.

use bracefly_core::pictures::Format;
use bracefly_core::render::GlyphBitmap;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory,
    ID2D1DeviceContext5, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Interface, Result};

/// COM on this thread, as long as it lives.
struct Com;

impl Com {
    /// Begins it; `None` when the thread has it in another way.
    fn begin() -> Option<Self> {
        // SAFETY: the call has no requirements, and dropping what it gives ends it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: it stands for a beginning on this thread, and nothing that the
        // functions below made outlives them.
        unsafe { CoUninitialize() };
    }
}

/// The picture in `bytes`, a file of the kind `format` with a picture of `raw` pixels,
/// at `size`, as [`bracefly_core::pictures::Decoder`] wants it.
pub(crate) fn decode(
    bytes: &[u8],
    format: Format,
    raw: (u32, u32),
    size: (u32, u32),
) -> Option<Vec<u8>> {
    let _com = Com::begin();
    let read = if format == Format::Svg {
        drawn(bytes, raw, size)
    } else {
        scaled(bytes, size)
    };
    match read {
        Ok(mut pixels) => {
            GlyphBitmap::make_straight(&mut pixels);
            Some(pixels)
        }
        Err(error) => {
            bracefly_core::report!("bracefly: a picture cannot be read: {error}");
            None
        }
    }
}

fn factory() -> Result<IWICImagingFactory> {
    // SAFETY: the thread has COM, and the class has that interface.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// The pixels of `source`, which has `size`, with colours multiplied by their alpha.
fn pixels_of(source: &IWICBitmapSource, (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let mut pixels = vec![0; 4 * width as usize * height as usize];
    // SAFETY: without a rectangle all of the picture is copied, and the list has room
    // for its rows of four bytes a pixel.
    unsafe { source.CopyPixels(std::ptr::null(), 4 * width, &mut pixels)? };
    Ok(pixels)
}

/// The first picture in `bytes` at `size`.
fn scaled(bytes: &[u8], (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let factory = factory()?;
    // SAFETY: the stream reads `bytes`, which outlive everything here, and every object
    // is used on this thread only.
    unsafe {
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let first = decoder.GetFrame(0)?;
        // Colours of a list, and those beside clear ones, mix rightly only after this.
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &first,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &converter,
            width,
            height,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        pixels_of(&scaler.cast()?, (width, height))
    }
}

/// The drawing in `bytes`, which is `raw` pixels large, at `size`.
fn drawn(bytes: &[u8], raw: (u32, u32), (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let factory = factory()?;
    #[expect(clippy::cast_precision_loss, reason = "sizes of a picture")]
    let [raw_width, raw_height, wide, high] = [raw.0, raw.1, width, height].map(|own| own as f32);
    let properties = D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_R8G8B8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..D2D1_RENDER_TARGET_PROPERTIES::default()
    };
    // From the size that the drawing gives itself to the one that is asked for.
    let matrix = [wide / raw_width, 0.0, 0.0, high / raw_height, 0.0, 0.0_f32];
    // SAFETY: every object is used on this thread only and outlives its use, and the
    // matrix is six numbers, as the call reads them.
    unsafe {
        let bitmap = factory.CreateBitmap(
            width,
            height,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapCacheOnLoad,
        )?;
        let direct: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = direct.CreateWicBitmapRenderTarget(&bitmap, &raw const properties)?;
        let context: ID2D1DeviceContext5 = target.cast()?;
        let stream = SHCreateMemStream(Some(bytes)).ok_or(E_FAIL)?;
        let view = D2D_SIZE_F {
            width: raw_width,
            height: raw_height,
        };
        let drawing = context.CreateSvgDocument(&stream, view)?;
        context.BeginDraw();
        context.Clear(None);
        context.SetTransform((&raw const matrix).cast());
        context.DrawSvgDocument(&drawing);
        context.EndDraw(None, None)?;
        pixels_of(&bitmap.cast()?, (width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::decode;
    use bracefly_core::pictures::Format;

    /// A picture of Windows with 2 by 2 pixels: red, green, and below them blue and
    /// white.
    fn bitmap() -> Vec<u8> {
        let mut bytes = b"BM".to_vec();
        let word = |own: u32| own.to_le_bytes();
        for own in [70, 0, 54, 40, 2, 2] {
            bytes.extend(word(own));
        }
        // One layer of 24 bits.
        bytes.extend([1, 0, 24, 0]);
        for own in [0, 16, 0, 0, 0, 0] {
            bytes.extend(word(own));
        }
        // From the lowest row on, blue first, each row filled up to four bytes.
        bytes.extend([255, 0, 0, 255, 255, 255, 0, 0]);
        bytes.extend([0, 0, 255, 0, 255, 0, 0, 0]);
        bytes
    }

    #[test]
    fn windows_reads_a_picture_at_any_size() {
        let bytes = bitmap();
        let whole = decode(&bytes, Format::Bmp, (2, 2), (2, 2)).expect("a picture");
        let expected = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255; 4],
        ];
        assert_eq!(whole.as_chunks::<4>().0, expected);
        let large = decode(&bytes, Format::Bmp, (2, 2), (20, 10)).expect("a picture");
        assert_eq!(large.len(), 4 * 20 * 10);
        assert_eq!(large[..4], [255, 0, 0, 255]);
        assert_eq!(large[large.len() - 4..], [255; 4]);
        // What is no picture gives none.
        assert_eq!(decode(&bytes[..40], Format::Bmp, (2, 2), (2, 2)), None);
        assert_eq!(decode(b"", Format::Png, (2, 2), (2, 2)), None);
    }

    #[test]
    fn windows_draws_an_svg_at_any_size() {
        let text = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\" \
                    viewBox=\"0 0 16 16\"><rect width=\"8\" height=\"16\" fill=\"#ff0000\"/>\
                    <circle cx=\"12\" cy=\"8\" r=\"3\" fill=\"#0000ff\" fill-opacity=\".5\"/></svg>";
        for side in [8, 32, 100_u32] {
            let own = decode(text.as_bytes(), Format::Svg, (8, 8), (side, side));
            let own = own.expect("a drawing");
            let pixel = |x: u32, y: u32| {
                let at = 4 * (y * side + x) as usize;
                [own[at], own[at + 1], own[at + 2], own[at + 3]]
            };
            assert_eq!(pixel(1, side / 2), [255, 0, 0, 255], "{side}");
            // The circle lets half of what is below it through, and nothing is there.
            let [red, green, blue, alpha] = pixel(side * 3 / 4, side / 2);
            assert_eq!((red, green, blue), (0, 0, 255), "{side}");
            assert!((120..136).contains(&alpha), "{side}: {alpha}");
            assert_eq!(pixel(side - 1, 0)[3], 0, "{side}");
        }
        assert_eq!(decode(b"<svg", Format::Svg, (8, 8), (8, 8)), None);
    }

    /// The icon in the README of the editor shows in its own preview.
    #[test]
    fn the_icon_of_the_editor_can_be_drawn() {
        let text = include_bytes!("../../../assets/icon/bracefly.svg");
        let own = decode(text, Format::Svg, (1024, 1024), (96, 96)).expect("a drawing");
        let colors = own.as_chunks::<4>().0;
        // The braces, a wing of each colour, and the night around them.
        for (color, least) in [
            ([255; 4], 900),
            ([255, 201, 61, 255], 300),
            ([255, 127, 80, 255], 200),
        ] {
            let shown = colors.iter().filter(|own| **own == color).count();
            assert!(shown > least, "{shown} of {color:?}");
        }
        let is_blue = |own: &&[u8; 4]| own[0] < 60 && own[2] > own[0] + 40 && own[3] == 255;
        assert!(colors.iter().filter(is_blue).count() > 2000);
    }
}
