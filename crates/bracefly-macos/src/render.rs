//! The Metal renderer.
//!
//! It draws a [`Frame`] of the core like the Direct3D renderer of Windows: one
//! instance per quad from the core's render module, a vertex and a fragment
//! function that macOS compiles at the start, and the atlas textures that Core
//! Text fills, one for coverage and one for emoji. It draws into the drawables
//! of the view's CAMetalLayer, and only when a frame differs from the last one;
//! the layer keeps showing the last frame meanwhile.

use std::ptr::NonNull;
use std::sync::OnceLock;

use bracefly_core::frame::{FontMetrics, Frame, TextFont, Viewport};
use bracefly_core::render::{FrameBands, GlyphAtlas, GlyphBitmap, GlyphTextures, Instance, Pixels};
use bracefly_core::ui::Style;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_foundation::{NSError, NSString, ns_string};
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLBlitCommandEncoder, MTLBuffer, MTLClearColor,
    MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLDrawable, MTLLanguageVersion, MTLLibrary,
    MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLRenderPipelineState,
    MTLResourceOptions, MTLSize, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};

use crate::Error;
use crate::text::WindowFonts;

/// The shader. macOS compiles it at the first start and keeps the result for
/// the later ones, so a build needs no Xcode.
const SHADER: &str = include_str!("../shaders/quad.metal");

/// A buffer of Metal.
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// A texture of Metal.
type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// A drawable's pixels on their way into a buffer the processor can read,
/// once the commands that copy them are complete.
struct Readback {
    buffer: Buffer,
    width: usize,
    height: usize,
}

/// What became of a frame.
pub(crate) enum Drawn {
    /// It shows, or the last one looks the same.
    Shown,
    /// It shows, and a check gets its pixels.
    Captured(Capture),
    /// The layer had no drawable for it.
    Owed,
}

/// Pixels copied from a drawable for a check.
pub(crate) struct Capture {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgba: Vec<u8>,
}

/// The textures that hold the rasterised glyphs.
struct AtlasTextures {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    /// The texture of the glyphs that take the colour of the text; none before
    /// the first frame.
    coverage: Option<Texture>,
    /// The texture of those with colours of their own; none before the first
    /// one shows.
    color: Option<Texture>,
}

impl AtlasTextures {
    /// The texture for `pixels`.
    const fn of(&mut self, pixels: Pixels) -> &mut Option<Texture> {
        match pixels {
            Pixels::Coverage => &mut self.coverage,
            Pixels::Color => &mut self.color,
        }
    }
}

impl GlyphTextures for AtlasTextures {
    type Error = Error;

    fn resize(&mut self, pixels: Pixels, side: u32) -> Result<(), Error> {
        let format = match pixels {
            Pixels::Coverage => MTLPixelFormat::R8Unorm,
            Pixels::Color => MTLPixelFormat::RGBA8Unorm,
        };
        // SAFETY: a plain two-dimensional texture without mipmaps.
        let description = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                format,
                side as usize,
                side as usize,
                false,
            )
        };
        description.setUsage(MTLTextureUsage::ShaderRead);
        let texture = self.device.newTextureWithDescriptor(&description);
        *self.of(pixels) = Some(texture.ok_or_else(|| Error::new("Metal gives no atlas texture"))?);
        Ok(())
    }

    fn upload(&mut self, x: u32, y: u32, bitmap: &GlyphBitmap) -> Result<(), Error> {
        if let Some(texture) = self.of(bitmap.pixels) {
            upload_glyph(texture, x, y, bitmap);
        }
        Ok(())
    }
}

/// What the renderers of all windows draw with.
struct Gpu {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
}

static GPU: OnceLock<Result<Gpu, Error>> = OnceLock::new();

/// Makes the device and the pipeline in a thread, while the main one still
/// waits for the connection to the window server. AppKit needs the driver of
/// the graphics for the first window as well.
pub(crate) fn prepare() {
    std::thread::spawn(|| {
        autoreleasepool(|_| {
            GPU.get_or_init(Gpu::new);
        });
    });
}

impl Gpu {
    fn new() -> Result<Self, Error> {
        let device =
            MTLCreateSystemDefaultDevice().ok_or_else(|| Error::new("no Metal device found"))?;
        crate::facts::draws_with(device.name().to_string());
        let options = MTLCompileOptions::new();
        // Every macOS would take its own newest version of the language.
        options.setLanguageVersion(MTLLanguageVersion::Version4_0);
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), Some(&options))
            .map_err(|error| ns_error("the shader cannot be compiled", &error))?;
        let vertex = library
            .newFunctionWithName(ns_string!("vs_main"))
            .ok_or_else(|| Error::new("the shader lacks vs_main"))?;
        let fragment = library
            .newFunctionWithName(ns_string!("ps_main"))
            .ok_or_else(|| Error::new("the shader lacks ps_main"))?;

        let description = MTLRenderPipelineDescriptor::new();
        description.setVertexFunction(Some(&vertex));
        description.setFragmentFunction(Some(&fragment));
        // SAFETY: a pipeline has eight colour attachments; this is the first.
        let target = unsafe { description.colorAttachments().objectAtIndexedSubscript(0) };
        target.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        target.setBlendingEnabled(true);
        target.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
        target.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        target.setRgbBlendOperation(MTLBlendOperation::Add);
        target.setSourceAlphaBlendFactor(MTLBlendFactor::One);
        target.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        target.setAlphaBlendOperation(MTLBlendOperation::Add);
        let pipeline = device
            .newRenderPipelineStateWithDescriptor_error(&description)
            .map_err(|error| ns_error("the pipeline cannot be built", &error))?;
        Ok(Self { device, pipeline })
    }
}

/// The renderer of one window.
pub(crate) struct Renderer {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    layer: Retained<CAMetalLayer>,
    glyphs: GlyphAtlas,
    textures: AtlasTextures,
    fonts: WindowFonts,
    /// The instances of the last frame, whose memory the next one takes.
    instances: Vec<Instance>,
    /// The buffer that the instances go into, and how many it holds.
    buffer: Option<(Buffer, usize)>,
    /// The commands of the last frame, which may still read the atlases and the
    /// instance buffer.
    last: Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>,
    size: (u32, u32),
    /// The pixels per point of the layer.
    scale: f64,
    /// The bands of the last presented frame.
    presented: Option<FrameBands>,
    /// Whether to report on the standard error what each frame presents
    /// (`BRACEFLY_TRACE`), for checks.
    trace: bool,
}

impl Renderer {
    /// Creates the renderer of a window, and sets up `layer` to show what it
    /// draws. With `capture`, the drawables stay readable for checks.
    pub(crate) fn new(layer: Retained<CAMetalLayer>, capture: bool) -> Result<Self, Error> {
        let gpu = GPU.get_or_init(Gpu::new).as_ref().map_err(Clone::clone)?;
        let (device, pipeline) = (gpu.device.clone(), gpu.pipeline.clone());
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| Error::new("Metal gives no command queue"))?;

        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        layer.setFramebufferOnly(!capture);
        layer.setOpaque(true);
        // The colours of the frame are sRGB, as on Windows; the system matches
        // them to the display.
        // SAFETY: the name is a constant of Core Graphics.
        let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        layer.setColorspace(srgb.as_deref());

        let textures = AtlasTextures {
            device: device.clone(),
            coverage: None,
            color: None,
        };
        Ok(Self {
            device,
            queue,
            pipeline,
            layer,
            glyphs: GlyphAtlas::new(),
            textures,
            fonts: WindowFonts::new()?,
            instances: Vec::new(),
            buffer: None,
            last: None,
            size: (0, 0),
            scale: 0.0,
            presented: None,
            trace: std::env::var_os("BRACEFLY_TRACE").is_some(),
        })
    }

    /// Fits the drawables to a view of `width` by `height` pixels at
    /// `scale` pixels per point.
    pub(crate) fn resize(&mut self, width: u32, height: u32, scale: f64) {
        if scale.to_bits() != self.scale.to_bits() {
            self.layer.setContentsScale(scale);
            self.scale = scale;
        }
        if width == 0 || height == 0 || (width, height) == self.size {
            return;
        }
        self.layer.setDrawableSize(CGSize {
            width: f64::from(width),
            height: f64::from(height),
        });
        self.size = (width, height);
    }

    /// Sets the text and the terminals in the fonts that `style` names, or in the
    /// shipped one when they are not installed or do not fit.
    pub(crate) fn choose_fonts(&mut self, style: &Style) {
        self.fonts.choose(style);
    }

    /// What became of the font chosen last for the text, and of that for the terminals.
    pub(crate) const fn chosen_fonts(&self) -> [TextFont; 2] {
        self.fonts.chosen()
    }

    /// The measures of the font of the interface, of that of the text and of that of
    /// the terminals in `style`, for a window of `scale`.
    pub(crate) fn font_metrics(&self, style: &Style, scale: f32) -> [FontMetrics; 3] {
        self.fonts.metrics(style, scale)
    }

    /// Whether a frame was presented before.
    pub(crate) const fn has_presented(&self) -> bool {
        self.presented.is_some()
    }

    /// The next frame is presented, whatever the last one looked like.
    pub(crate) fn forget_presented(&mut self) {
        self.presented = None;
    }

    /// Draws `frame`, which the app made for `viewport`, and presents it,
    /// unless it equals the last frame. With `capture` it always draws and
    /// also returns the drawn pixels, as rows of red, green, blue and alpha,
    /// for checks. With `in_step`, while the user resizes the window, it shows
    /// together with the new size, and not a moment later.
    pub(crate) fn render(
        &mut self,
        frame: &Frame,
        viewport: &Viewport,
        capture: bool,
        in_step: bool,
    ) -> Result<Drawn, Error> {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return Ok(Drawn::Shown);
        }
        // The last frame may still read the atlases and the instance buffer.
        if let Some(last) = self.last.take() {
            last.waitUntilCompleted();
        }
        self.glyphs.instances(
            frame,
            viewport,
            &mut self.fonts,
            &mut self.textures,
            &mut self.instances,
        )?;
        let bands = self
            .glyphs
            .bands(frame.background, &self.instances, self.size);
        let unchanged = self
            .presented
            .as_ref()
            .and_then(|previous| bands.changed_rows(previous))
            .is_some_and(|rows| rows.is_empty());
        if unchanged && !capture {
            if self.trace {
                bracefly_core::report!("bracefly: frame unchanged, not presented");
            }
            return Ok(Drawn::Shown);
        }
        let buffer = self.instance_buffer(self.instances.len())?;
        let instances = &self.instances;
        // SAFETY: the buffer holds at least `instances.len()` instances, and
        // the GPU no longer reads it, since the last frame is complete.
        unsafe {
            std::ptr::copy_nonoverlapping(
                instances.as_ptr(),
                buffer.contents().cast::<Instance>().as_ptr(),
                instances.len(),
            );
        }
        self.layer.setPresentsWithTransaction(in_step);
        let Some(drawable) = self.layer.nextDrawable() else {
            return Ok(Drawn::Owed);
        };
        let texture = drawable.texture();

        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: a render pass has eight colour attachments; this is the
        // first.
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(&texture));
        target.setLoadAction(MTLLoadAction::Clear);
        target.setStoreAction(MTLStoreAction::Store);
        let [red, green, blue, alpha] = frame.background.to_f32().map(f64::from);
        target.setClearColor(MTLClearColor {
            red,
            green,
            blue,
            alpha,
        });
        let commands = self
            .queue
            .commandBuffer()
            .ok_or_else(|| Error::new("Metal gives no command buffer"))?;
        let encoder = commands
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or_else(|| Error::new("Metal gives no render encoder"))?;
        encoder.setRenderPipelineState(&self.pipeline);
        #[expect(
            clippy::cast_precision_loss,
            reason = "window sizes are far below 2^24"
        )]
        let viewport = [width as f32, height as f32];
        // Without an emoji nothing reads the second texture, but the shader
        // names it.
        let coverage = self.textures.coverage.as_deref();
        let color = self.textures.color.as_deref().or(coverage);
        // SAFETY: the buffer and the atlases live until the commands complete,
        // since the renderer keeps them and waits for the commands before it
        // writes them again; the viewport bytes are copied by the call; the
        // shader reads four vertices of `instances.len()` instances.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer), 0, 0);
            encoder.setVertexBytes_length_atIndex(
                NonNull::from(&viewport).cast(),
                size_of_val(&viewport),
                1,
            );
            encoder.setFragmentTexture_atIndex(coverage, 0);
            encoder.setFragmentTexture_atIndex(color, 1);
            if !instances.is_empty() {
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                    instances.len(),
                );
            }
        }
        encoder.endEncoding();
        let readback = if capture {
            Some(self.copy_for_capture(&commands, &texture)?)
        } else {
            None
        };
        if in_step {
            commands.commit();
            commands.waitUntilScheduled();
            drawable.present();
        } else {
            commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
            commands.commit();
        }
        crate::facts::frame_shows();
        if self.trace {
            bracefly_core::report!("bracefly: frame presented");
        }
        self.presented = Some(bands);
        let captured = readback.map(|readback| {
            commands.waitUntilCompleted();
            read_capture(&readback)
        });
        self.last = Some(commands);
        Ok(captured.map_or(Drawn::Shown, Drawn::Captured))
    }

    /// Adds to `commands` a copy of `texture` into a buffer the processor can
    /// read once the commands are complete.
    fn copy_for_capture(
        &self,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        texture: &ProtocolObject<dyn MTLTexture>,
    ) -> Result<Readback, Error> {
        let (width, height) = (texture.width(), texture.height());
        let row = width * 4;
        let buffer = self
            .device
            .newBufferWithLength_options(row * height, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| Error::new("Metal gives no buffer for the capture"))?;
        let blit = commands
            .blitCommandEncoder()
            .ok_or_else(|| Error::new("Metal gives no blit encoder"))?;
        // SAFETY: the buffer holds the whole texture, row after row, and lives
        // until the commands complete.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                texture,
                0,
                0,
                MTLOrigin { x: 0, y: 0, z: 0 },
                MTLSize {
                    width,
                    height,
                    depth: 1,
                },
                &buffer,
                0,
                row,
                row * height,
            );
        }
        blit.endEncoding();
        Ok(Readback {
            buffer,
            width,
            height,
        })
    }

    /// The instance buffer, grown to hold at least `count` instances.
    fn instance_buffer(&mut self, count: usize) -> Result<Buffer, Error> {
        if let Some((buffer, capacity)) = &self.buffer
            && *capacity >= count
        {
            return Ok(buffer.clone());
        }
        let capacity = count.max(1024).next_power_of_two();
        let buffer = self
            .device
            .newBufferWithLength_options(
                capacity * size_of::<Instance>(),
                MTLResourceOptions::StorageModeShared,
            )
            .ok_or_else(|| Error::new("Metal gives no instance buffer"))?;
        self.buffer = Some((buffer.clone(), capacity));
        Ok(buffer)
    }
}

/// Copies `bitmap` into its atlas with its top left corner at `x`, `y`.
fn upload_glyph(atlas: &ProtocolObject<dyn MTLTexture>, x: u32, y: u32, bitmap: &GlyphBitmap) {
    let region = MTLRegion {
        origin: MTLOrigin {
            x: x as usize,
            y: y as usize,
            z: 0,
        },
        size: MTLSize {
            width: bitmap.width as usize,
            height: bitmap.height as usize,
            depth: 1,
        },
    };
    let Some(bytes) = NonNull::new(bitmap.data.as_ptr().cast_mut()) else {
        return;
    };
    // SAFETY: the bitmap holds `height` rows of `width` pixels of the kind
    // that the texture has, which fit into the atlas at the place the core
    // gave; the GPU does not read the atlas now, since the last frame is
    // complete.
    unsafe {
        atlas.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
            region,
            0,
            bytes.cast(),
            (bitmap.width * bitmap.pixels.bytes()) as usize,
        );
    }
}

/// The pixels of a completed readback, converted from blue, green, red and
/// alpha to red, green, blue and alpha.
fn read_capture(readback: &Readback) -> Capture {
    let Readback {
        buffer,
        width,
        height,
    } = readback;
    // SAFETY: the buffer holds `height` rows of `width` pixels of four bytes,
    // written by the completed commands.
    let pixels = unsafe {
        std::slice::from_raw_parts(buffer.contents().cast::<u8>().as_ptr(), width * height * 4)
    };
    let mut rgba = Vec::with_capacity(pixels.len());
    for [blue, green, red, _] in pixels.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[*red, *green, *blue, 255]);
    }
    Capture {
        width: *width,
        height: *height,
        rgba,
    }
}

/// An error that names what failed and gives the system's reason.
fn ns_error(what: &str, error: &NSError) -> Error {
    Error::new(format!("{what}: {}", error.localizedDescription()))
}

#[cfg(test)]
mod tests {
    use bracefly_core::frame::{Color, Fill, Frame, Quad, Rect, Viewport};
    use bracefly_core::render::covered;
    use bracefly_core::ui::Style;
    use objc2_quartz_core::CAMetalLayer;

    use super::{Drawn, Gpu, Renderer};

    /// Nothing compiles the shader before a program starts, so an error in it
    /// has to show here.
    #[test]
    fn the_shader_compiles_and_makes_a_pipeline() {
        if let Err(error) = Gpu::new() {
            panic!("{error}");
        }
    }

    #[test]
    fn the_shader_draws_every_shape_as_the_core_says() {
        let size = (240_u16, 100_u16);
        let renderer = Renderer::new(CAMetalLayer::new(), true);
        let mut renderer = renderer.unwrap_or_else(|error| panic!("{error}"));
        renderer.resize(u32::from(size.0), u32::from(size.1), 1.0);
        let [interface, text, terminal] = renderer.font_metrics(&Style::default(), 1.0);
        let viewport = Viewport {
            width: u32::from(size.0),
            height: u32::from(size.1),
            scale: 1.0,
            text,
            terminal,
            interface,
            ..Viewport::default()
        };
        let quad = |[x, y, width, height]: [f32; 4], radius: f32, fill: Fill| Quad {
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            color: Color::rgb(250, 200, 120),
            radius,
            fill,
        };
        // A shadow, a round one, one whose corners are taken off, and a line.
        let frame = Frame {
            background: Color::rgb(30, 31, 34),
            quads: vec![
                quad([20.0, 20.0, 40.0, 40.0], 8.0, Fill::Shadow(10.0)),
                quad([90.0, 10.0, 60.0, 30.0], 12.0, Fill::Whole),
                quad([90.0, 50.0, 60.0, 40.0], 0.0, Fill::Whole),
                Quad {
                    color: Color::rgb(30, 31, 34),
                    ..quad([90.0, 50.0, 60.0, 40.0], 14.0, Fill::Corners)
                },
                quad([160.0, 10.0, 60.0, 80.0], 9.0, Fill::Edge(1.5)),
            ],
            ..Frame::default()
        };
        let drawn = renderer.render(&frame, &viewport, true, false);
        let Ok(Drawn::Captured(drawn)) = drawn else {
            panic!("no picture");
        };
        let places = (0..size.1).flat_map(|row| (0..size.0).map(move |column| (column, row)));
        let pixels = drawn.rgba.as_chunks::<4>().0;
        assert_eq!(pixels.len(), usize::from(size.0) * usize::from(size.1));
        for (pixel, (column, row)) in pixels.iter().zip(places) {
            let at = [f32::from(column) + 0.5, f32::from(row) + 0.5];
            let mut expected = frame.background.to_f32();
            for instance in &renderer.instances {
                let [x, y, width, height] = instance.rect;
                if !(x..x + width).contains(&at[0]) || !(y..y + height).contains(&at[1]) {
                    continue;
                }
                let part = covered(instance, at) * instance.color[3];
                for (below, over) in expected.iter_mut().zip(instance.color) {
                    *below = *below * (1.0 - part) + over * part;
                }
            }
            for (byte, expected) in pixel.iter().zip(expected).take(3) {
                let is_near = (f32::from(*byte) - expected * 255.0).abs() < 2.5;
                assert!(is_near, "{column} {row}: {pixel:?} for {expected}");
            }
        }
    }
}
