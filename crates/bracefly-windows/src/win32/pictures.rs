//! The Windows Imaging Component and Direct2D, as far as they decode pictures.

use super::*;

constants! {
    GUID {
        CLSID_WICImagingFactory = GUID::from_u128(0xcacaf262_9370_4615_a13b_9f5539da4c0a),
        GUID_WICPixelFormat32bppPRGBA = GUID::from_u128(0x3cc4a650_a527_4d37_a916_3142c7ebedba),
    }
}

numbers! {
    WICDecodeOptions(i32) {
        WICDecodeMetadataCacheOnDemand = 0,
    }
    WICBitmapPaletteType(i32) {
        WICBitmapPaletteTypeCustom = 0,
    }
    WICBitmapInterpolationMode(i32) {
        WICBitmapInterpolationModeHighQualityCubic = 4,
    }
    WICBitmapDitherType(i32) {
        WICBitmapDitherTypeNone = 0,
    }
    WICBitmapCreateCacheOption(i32) {
        WICBitmapCacheOnLoad = 2,
    }
    D2D1_ALPHA_MODE(i32) {
        D2D1_ALPHA_MODE_PREMULTIPLIED = 1,
    }
    D2D1_FACTORY_TYPE(i32) {
        D2D1_FACTORY_TYPE_SINGLE_THREADED = 0,
    }
}

structures! {
    D2D1_RENDER_TARGET_PROPERTIES {
        r#type: i32,
        pixelFormat: D2D1_PIXEL_FORMAT,
        dpiX: f32,
        dpiY: f32,
        usage: i32,
        minLevel: i32,
    }
    D2D1_PIXEL_FORMAT {
        format: DXGI_FORMAT,
        alphaMode: D2D1_ALPHA_MODE,
    }
    D2D_SIZE_F {
        width: f32,
        height: f32,
    }
}

interfaces! {
    ID2D1Factory: IUnknown = 0x06152247_6f50_465a_9245_118bfd3b6007 {
        13 fn CreateWicBitmapRenderTarget(
            bitmap: &IWICBitmap, properties: *const D2D1_RENDER_TARGET_PROPERTIES,
        ) => ID2D1RenderTarget;
    }
    ID2D1RenderTarget: IUnknown = 0x2cd90694_12e2_11dc_9fed_001143a055f9 {
        30 fn SetTransform(matrix: *const [f32; 6]);
        47 fn Clear(color: Option<*const c_void>);
        48 fn BeginDraw();
        49 fn EndDraw(
            first: Option<*mut u64>, second: Option<*mut u64>,
        ) -> HRESULT as Result<()>;
    }
    ID2D1DeviceContext5: ID2D1RenderTarget = 0x7836d248_68cc_4df6_b9e8_de991bf62eb7 {
        115 fn CreateSvgDocument(stream: &IStream, size: D2D_SIZE_F) => ID2D1SvgDocument;
        116 fn DrawSvgDocument(drawing: &ID2D1SvgDocument);
    }
    ID2D1SvgDocument: IUnknown = 0x86b88e4d_afa4_4d7b_88e4_68a51c4a0aec {}
    IStream: IUnknown = 0x0000000c_0000_0000_c000_000000000046 {}
    IWICBitmapSource: IUnknown = 0x00000120_a8f2_4877_ba0a_fd2b6645fb94 {
        7 fn CopyPixels(area: *const c_void, row: u32, pixels: &mut [u8]) as (
                area => *const c_void, row => u32, count(pixels) => u32,
                pixels.as_mut_ptr() => *mut u8,
            ) -> HRESULT as Result<()>;
    }
    IWICBitmap: IWICBitmapSource = 0x00000121_a8f2_4877_ba0a_fd2b6645fb94 {}
    IWICBitmapDecoder: IUnknown = 0x9edde9e7_8dee_47ea_99df_e6faf2ed44bf {
        13 fn GetFrame(place: u32) => IWICBitmapFrameDecode;
    }
    IWICBitmapFrameDecode: IWICBitmapSource = 0x3b16811b_6a43_4ec9_a813_3d930c13b940 {}
    IWICBitmapScaler: IWICBitmapSource = 0x00000302_a8f2_4877_ba0a_fd2b6645fb94 {
        8 fn Initialize(
            source: &IWICBitmapSource, width: u32, height: u32, how: WICBitmapInterpolationMode,
        ) -> HRESULT as Result<()>;
    }
    IWICFormatConverter: IWICBitmapSource = 0x00000301_a8f2_4877_ba0a_fd2b6645fb94 {
        8 fn Initialize(
            source: &IWICBitmapSource, format: *const GUID, dither: WICBitmapDitherType,
            palette: Option<&IUnknown>, alpha: f64, kind: WICBitmapPaletteType,
        ) -> HRESULT as Result<()>;
    }
    IWICImagingFactory: IUnknown = 0xec5ec8a9_c395_4314_9c77_54d7a935ff70 {
        4 fn CreateDecoderFromStream(
            stream: &IStream, vendor: *const GUID, options: WICDecodeOptions,
        ) => IWICBitmapDecoder;
        10 fn CreateFormatConverter() => IWICFormatConverter;
        11 fn CreateBitmapScaler() => IWICBitmapScaler;
        14 fn CreateStream() => IWICStream;
        17 fn CreateBitmap(
            width: u32, height: u32, format: *const GUID, option: WICBitmapCreateCacheOption,
        ) => IWICBitmap;
    }
    IWICStream: IStream = 0x135ff860_22b7_4ddf_b0f6_218f4f299a43 {
        16 fn InitializeFromMemory(bytes: &[u8])
            as (bytes.as_ptr() => *const u8, count(bytes) => u32) -> HRESULT as Result<()>;
    }
}

functions! {
    "d2d1.dll" {
        fn D2D1CreateFactory(kind: D2D1_FACTORY_TYPE) as (
                kind => D2D1_FACTORY_TYPE, &ID2D1Factory::ID => *const GUID,
                null() => *const c_void,
            ) => ID2D1Factory;
    }
    "shlwapi.dll" {
        fn SHCreateMemStream(bytes: &[u8])
            as (bytes.as_ptr() => *const u8, count(bytes) => u32) -> Option<IStream>;
    }
}
