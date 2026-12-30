//! The renderer of a window.
//!
//! It draws a [`Frame`] of the core: a background colour and quads, one instance
//! each. The instances, the bookkeeping of the glyph atlas and the bands come
//! from the core's render module, which the Metal renderer shares, and the
//! drawing is done by the [`Device`] that all windows share. The swap chain uses
//! the flip model with FLIP_SEQUENTIAL and a waitable object with a frame
//! latency of one, and a frame is drawn only when the window asks for one.

use std::rc::Rc;

use bracefly_core::frame::{Color, FontMetrics, Frame, TextFont, Viewport};
use bracefly_core::render::{FrameBands, GlyphAtlas, Instance};
use bracefly_core::ui::Style;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_PRESENT_PARAMETERS,
    DXGI_RGBA, DXGI_SCALING_NONE, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISwapChain2,
};
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::core::{Error, Interface, Result};

use crate::device::{AtlasTextures, Capture, Device, Picture, Textures};
use crate::text::WindowFonts;

/// The swap chain of a window, which belongs to one device.
struct Surface {
    swap_chain: IDXGISwapChain2,
    /// Signalled when the swap chain can take the next frame.
    frame_latency: HANDLE,
    /// The size of the buffers in pixels.
    size: (u32, u32),
    /// What draws into the back buffer; none while the size changes.
    target: Option<ID3D11RenderTargetView>,
    /// The colour around the buffers, none before the first frame.
    surroundings: Option<Color>,
}

impl Surface {
    /// A swap chain of `device` for `window`, with buffers of `size` pixels.
    fn new(device: &Device, window: HWND, size: (u32, u32)) -> Result<Self> {
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_NONE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: swap_chain_flags().0.cast_unsigned(),
            ..Default::default()
        };
        // SAFETY: every call receives interfaces and descriptions that live
        // for the call, and the window handle belongs to this thread.
        let mut surface = unsafe {
            let adapter: IDXGIAdapter = device.device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let swap_chain: IDXGISwapChain2 = factory
                .CreateSwapChainForHwnd(&device.device, window, &raw const description, None, None)?
                .cast()?;
            factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER)?;
            swap_chain.SetMaximumFrameLatency(1)?;
            Self {
                frame_latency: swap_chain.GetFrameLatencyWaitableObject(),
                swap_chain,
                size,
                target: None,
                surroundings: None,
            }
        };
        surface.target = Some(device.target(&surface.buffer()?)?);
        Ok(surface)
    }

    /// Fits the buffers to `size` pixels, when they have another one.
    fn fit(&mut self, device: &Device, size: (u32, u32)) -> Result<()> {
        if size == self.size {
            return Ok(());
        }
        self.target = None;
        // SAFETY: the target, the only reference to the buffers of the swap
        // chain, is released before they are resized.
        unsafe {
            device.context.OMSetRenderTargets(None, None);
            device.context.Flush();
            self.swap_chain.ResizeBuffers(
                0,
                size.0,
                size.1,
                DXGI_FORMAT_UNKNOWN,
                swap_chain_flags(),
            )?;
        }
        self.target = Some(device.target(&self.buffer()?)?);
        self.size = size;
        Ok(())
    }

    /// Shows `color` from the next frame on where a window that grows is ahead
    /// of its buffers, which would be black.
    fn surround(&mut self, color: Color) -> Result<()> {
        if self.surroundings != Some(color) {
            let [r, g, b, a] = color.to_f32();
            // SAFETY: the colour lives for the call.
            unsafe {
                self.swap_chain
                    .SetBackgroundColor(&DXGI_RGBA { r, g, b, a })?;
            };
            self.surroundings = Some(color);
        }
        Ok(())
    }

    /// The back buffer.
    fn buffer(&self) -> Result<ID3D11Texture2D> {
        // SAFETY: the first buffer, which every swap chain has.
        unsafe { self.swap_chain.GetBuffer(0) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to this surface, and nothing waits for it
        // any more.
        unsafe {
            let _ = CloseHandle(self.frame_latency);
        }
    }
}

/// What became of a frame.
#[derive(Default)]
pub(crate) struct Drawn {
    /// Whether it showed something new, so that it was drawn and presented.
    pub(crate) is_new: bool,
    /// Its pixels, for a check that asked for them.
    pub(crate) capture: Option<Capture>,
}

/// The renderer of one window.
pub(crate) struct Renderer {
    window: HWND,
    device: Rc<Device>,
    /// None until the first frame that the device draws.
    surface: Option<Surface>,
    /// The size of the client area in pixels, zero before it is known.
    size: (u32, u32),
    fonts: WindowFonts,
    glyphs: GlyphAtlas,
    textures: Textures,
    /// The instances of the last frame, whose memory the next one takes.
    instances: Vec<Instance>,
    /// The bands of the last presented frame.
    presented: Option<FrameBands>,
    /// Whether the window has shown a frame, which stays until the next one
    /// also when the device changes.
    pub(crate) has_shown: bool,
    /// Whether to report on the standard error what each frame presents.
    is_traced: bool,
}

impl Renderer {
    /// A renderer for `window` that draws with the device of the moment.
    pub(crate) fn new(window: HWND) -> Result<Self> {
        Ok(Self {
            window,
            device: crate::device::current()?,
            surface: None,
            size: (0, 0),
            fonts: WindowFonts::new()?,
            glyphs: GlyphAtlas::new(),
            textures: Textures::default(),
            instances: Vec::new(),
            presented: None,
            has_shown: false,
            is_traced: crate::device::is_traced(),
        })
    }

    /// Whether the processor draws the window instead of a graphics card.
    pub(crate) fn is_software(&self) -> bool {
        self.device.is_software
    }

    /// Whether the window draws with `device`.
    pub(crate) fn draws_with(&self, device: &Rc<Device>) -> bool {
        Rc::ptr_eq(&self.device, device)
    }

    /// Whether the device of the window is of no use any more.
    pub(crate) fn is_lost(&self) -> bool {
        self.device.is_lost()
    }

    /// Makes the device of the window count as lost, because the window cannot
    /// draw with it. The software device stays, because nothing comes after it;
    /// returns whether it was another one.
    pub(crate) fn give_up(&self) -> bool {
        if !self.device.is_software {
            self.device.give_up();
        }
        !self.device.is_software
    }

    /// Draws with `device` from the next frame on. Until then the window shows
    /// the last one.
    pub(crate) fn change_device(&mut self, device: Rc<Device>) {
        // A window has only one swap chain of the flip model at a time.
        self.let_go();
        self.device = device;
        self.glyphs.forget_textures();
    }

    /// Lets go of what the window has on its device, which other windows may go
    /// on drawing with. Direct3D keeps what is still bound or not worked off.
    fn let_go(&mut self) {
        self.surface = None;
        self.textures = Textures::default();
        // SAFETY: each picture binds all that it needs anew.
        unsafe {
            self.device.context.ClearState();
            self.device.context.Flush();
        }
    }

    /// Fits the next frame to a client area of `width` by `height` pixels.
    pub(crate) const fn resize(&mut self, width: u32, height: u32) {
        if width != 0 && height != 0 {
            self.size = (width, height);
        }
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

    /// Draws `frame`, which is laid out for `viewport`, and presents it, unless
    /// the window shows the same already. With `capture` it is drawn in any case
    /// and its pixels are returned, for checks.
    pub(crate) fn render(
        &mut self,
        frame: &Frame,
        viewport: &Viewport,
        capture: bool,
    ) -> Result<Drawn> {
        // Asked here, so that a window at rest learns it from a frame that
        // changes nothing.
        if self.device.is_lost() {
            return Err(Error::from(DXGI_ERROR_DEVICE_REMOVED));
        }
        if self.size == (0, 0) {
            return Ok(Drawn::default());
        }
        let mut textures = AtlasTextures {
            device: &self.device,
            textures: &mut self.textures,
        };
        self.glyphs.instances(
            frame,
            viewport,
            &mut self.fonts,
            &mut textures,
            &mut self.instances,
        )?;
        let instances = &self.instances;
        let bands = self.glyphs.bands(frame.background, instances, self.size);
        let dirty = self
            .presented
            .as_ref()
            .and_then(|previous| bands.changed_rows(previous));
        if !capture && dirty.as_ref().is_some_and(Vec::is_empty) {
            // Nothing changed: no drawing and no presenting (B3).
            if self.is_traced {
                bracefly_core::report!("bracefly: frame unchanged, not presented");
            }
            return Ok(Drawn::default());
        }
        let surface = match &mut self.surface {
            Some(surface) => surface,
            none => none.insert(Surface::new(&self.device, self.window, self.size)?),
        };
        // Waiting for the swap chain keeps the latency at one frame.
        // SAFETY: the handle lives as long as the surface.
        unsafe {
            let _ = WaitForSingleObjectEx(surface.frame_latency, 1000, true);
        }
        // Several sizes since the last frame cost one change of the buffers.
        surface.fit(&self.device, self.size)?;
        surface.surround(frame.background)?;
        let Some(target) = &surface.target else {
            return Ok(Drawn::default());
        };
        self.device.draw(&Picture {
            target,
            size: self.size,
            background: frame.background.to_f32(),
            instances,
            textures: &self.textures,
        })?;
        let capture = if capture {
            Some(self.device.read(&surface.buffer()?)?)
        } else {
            None
        };
        // The whole frame is drawn; the compositor is told which bands changed,
        // so that it updates only those.
        let mut rects = dirty_rects(dirty.as_deref().unwrap_or_default(), self.size);
        let parameters = DXGI_PRESENT_PARAMETERS {
            DirtyRectsCount: u32::try_from(rects.len()).unwrap_or(0),
            pDirtyRects: if rects.is_empty() {
                std::ptr::null_mut()
            } else {
                rects.as_mut_ptr()
            },
            ..Default::default()
        };
        // SAFETY: the parameters point to rectangles that live for the call.
        unsafe {
            surface
                .swap_chain
                .Present1(1, DXGI_PRESENT(0), &raw const parameters)
                .ok()?;
        }
        if self.is_traced {
            bracefly_core::report!(
                "bracefly: frame presented with {} dirty rectangles",
                parameters.DirtyRectsCount
            );
        }
        crate::facts::frame_shows();
        self.presented = Some(bands);
        self.has_shown = true;
        Ok(Drawn {
            is_new: true,
            capture,
        })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.let_go();
    }
}

fn swap_chain_flags() -> DXGI_SWAP_CHAIN_FLAG {
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
}

/// The rectangles of the bands in `rows` across a window of `size`.
fn dirty_rects(rows: &[(u32, u32)], size: (u32, u32)) -> Vec<RECT> {
    let width = i32::try_from(size.0).unwrap_or(i32::MAX);
    rows.iter()
        .map(|&(top, bottom)| RECT {
            left: 0,
            top: i32::try_from(top).unwrap_or(i32::MAX),
            right: width,
            bottom: i32::try_from(bottom).unwrap_or(i32::MAX),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use bracefly_core::frame::{Color, Fill, Frame, Glyph, Layer, Quad, Rect, Viewport};
    use bracefly_core::render::covered;
    use bracefly_core::ui::Style;
    use windows::Win32::Graphics::Direct3D11::ID3D11Device;
    use windows::core::Interface;

    use super::Renderer;
    use crate::device::{Capture, Device};
    use crate::hidden::HiddenWindow;

    const SIZE: (u32, u32) = (300, 100);

    /// A renderer with its window, which never shows.
    struct Window {
        // Dropped first: its swap chain belongs to the window.
        renderer: Renderer,
        viewport: Viewport,
        _window: HiddenWindow,
    }

    impl Window {
        fn new() -> Self {
            let window = HiddenWindow::new();
            let mut renderer = Renderer::new(window.0).expect("a renderer");
            renderer.resize(SIZE.0, SIZE.1);
            let [interface, text, terminal] = renderer.font_metrics(&Style::default(), 1.5);
            let viewport = Viewport {
                width: SIZE.0,
                height: SIZE.1,
                scale: 1.5,
                text,
                terminal,
                interface,
                ..Viewport::default()
            };
            Self {
                renderer,
                viewport,
                _window: window,
            }
        }

        /// The pixels of a frame with `text`.
        fn draw(&mut self, text: &str) -> Capture {
            let frame = self.frame(text);
            let drawn = self.renderer.render(&frame, &self.viewport, true);
            drawn.expect("a frame").capture.expect("its pixels")
        }

        /// A frame with `text` over a quad that lets some of the ground through.
        fn frame(&self, text: &str) -> Frame {
            let cell = self.viewport.text.cell_width;
            let glyph = |(character, x): (char, f32)| Glyph {
                character,
                x,
                baseline: 40.0,
                color: Color::rgb(250, 200, 120),
            };
            let places = std::iter::successors(Some(8.0), |x| Some(x + 2.0 * cell));
            let rect = Rect {
                x: 20.0,
                y: 24.0,
                width: 90.0,
                height: 40.0,
            };
            Frame {
                background: Color::rgb(30, 31, 34),
                quads: vec![Quad {
                    rect,
                    color: Color::rgb(80, 120, 240).with_alpha(90),
                    ..Quad::default()
                }],
                glyphs: text.chars().zip(places).map(glyph).collect(),
                ..Frame::default()
            }
        }
    }

    /// Whether `device` still has a picture bound that it took texels from.
    fn has_textures(device: &Device) -> bool {
        let mut views = [None, None];
        // SAFETY: there is room for both views.
        unsafe {
            device
                .context
                .PSGetShaderResources(0, Some(views.as_mut_slice()));
        }
        views.iter().any(Option::is_some)
    }

    /// How many references to `device` there are, with this one.
    fn references(device: &ID3D11Device) -> u32 {
        let other = std::mem::ManuallyDrop::new(device.clone());
        // SAFETY: this gives back the reference that `other` took and will not
        // give back itself.
        unsafe { (other.vtable().base__.Release)(other.as_raw()) }
    }

    /// Whether `one` and `other` show the same: a device may round the mixture
    /// of two colours up where another one rounds it down.
    fn looks_like(one: &Capture, other: &Capture) -> bool {
        let is_near = |(one, other): (&u8, &u8)| one.abs_diff(*other) <= 1;
        (one.width, one.height) == (other.width, other.height)
            && one.rgba.iter().zip(&other.rgba).all(is_near)
    }

    #[test]
    fn a_window_shows_the_same_with_another_device() {
        let text = "Ag\u{1F600}x";
        let mut window = Window::new();
        let mut other = Window::new();
        let software = Rc::clone(&window.renderer.device);
        assert!(other.renderer.draws_with(&software) && window.renderer.is_software());
        let before = window.draw(text);
        assert_eq!((before.width, before.height), (300, 100));
        // The text, the yellow of the emoji and the ground are there.
        let pixels = before.rgba.as_chunks::<4>().0;
        let is_yellow = |[red, green, blue, _]: &[u8; 4]| {
            *red > 230 && (180..=240).contains(green) && *blue < 90
        };
        assert!(pixels.contains(&[250, 200, 120, 255]));
        assert!(pixels.iter().any(is_yellow));
        assert_eq!(pixels[0], [30, 31, 34, 255]);
        assert!(!looks_like(&before, &window.draw("Ag")));
        let beside = other.draw("xyz");

        // Where there is no graphics card, a second software device shows as
        // much, but for the rounding.
        let hardware = Device::hardware().or_else(|_| Device::software());
        let hardware = Rc::new(hardware.expect("a device"));
        for device in [&hardware, &software, &hardware] {
            let last = Rc::clone(&window.renderer.device);
            assert!(has_textures(&last));
            window.renderer.change_device(Rc::clone(device));
            assert!(!has_textures(&last));
            assert!(window.renderer.draws_with(device));
            let after = window.draw(text);
            assert!(looks_like(&before, &after));
            // The other window goes on, with the glyphs that it has.
            assert!(looks_like(&beside, &other.draw("xyz")));
            assert!(looks_like(&after, &window.draw(text)));
        }
        // Once no window draws with it, nothing keeps a device and its memory,
        // also before the next frame.
        other.renderer.change_device(Rc::clone(&hardware));
        let raw = software.device.clone();
        assert_eq!(Rc::strong_count(&software), 1);
        drop(software);
        assert_eq!(references(&raw), 1);
        assert!(looks_like(&beside, &other.draw("xyz")));
        drop((window, other));
        assert_eq!(Rc::strong_count(&hardware), 1);
    }

    #[test]
    fn the_shader_draws_every_shape_as_the_core_says() {
        let mut window = Window::new();
        let rect = |x: f32, y: f32, width: f32, height: f32| Rect {
            x,
            y,
            width,
            height,
        };
        let quad = |rect: Rect, radius: f32, fill: Fill| Quad {
            rect,
            color: Color::rgb(250, 200, 120),
            radius,
            fill,
        };
        // A shadow, a round one, one whose corners are taken off, a line, and
        // parts of them at the edges of a layer.
        let shapes = [
            quad(rect(20.0, 20.0, 40.0, 40.0), 8.0, Fill::Shadow(10.0)),
            quad(rect(90.0, 10.0, 60.0, 30.0), 12.0, Fill::Whole),
            quad(rect(90.0, 50.0, 60.0, 40.0), 0.0, Fill::Whole),
            quad(rect(160.0, 10.0, 60.0, 80.0), 9.0, Fill::Edge(1.5)),
            quad(rect(230.0, 5.0, 60.0, 30.0), 200.0, Fill::Edge(3.0)),
        ];
        let layer = Layer {
            clip: Some(rect(12.0, 24.0, 262.0, 57.0)),
            quads: shapes
                .iter()
                .map(|quad| Quad {
                    color: Color::rgb(80, 120, 240).with_alpha(90),
                    ..*quad
                })
                .collect(),
            ..Layer::default()
        };
        let mut quads = shapes.to_vec();
        quads.push(Quad {
            color: Color::rgb(30, 31, 34),
            ..quad(rect(90.0, 50.0, 60.0, 40.0), 14.0, Fill::Corners)
        });
        let frame = Frame {
            background: Color::rgb(30, 31, 34),
            quads,
            overlay: layer,
            ..Frame::default()
        };
        for device in [
            Device::software(),
            Device::hardware().or_else(|_| Device::software()),
        ] {
            window
                .renderer
                .change_device(Rc::new(device.expect("a device")));
            let drawn = window.renderer.render(&frame, &window.viewport, true);
            let drawn = drawn.expect("a frame").capture.expect("its pixels");
            let places = (0..100_u16).flat_map(|row| (0..300_u16).map(move |column| (column, row)));
            for (pixel, (column, row)) in drawn.rgba.as_chunks::<4>().0.iter().zip(places) {
                let at = [f32::from(column) + 0.5, f32::from(row) + 0.5];
                let mut expected = frame.background.to_f32();
                for instance in &window.renderer.instances {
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

    #[test]
    fn a_frame_that_changes_nothing_is_drawn_after_a_change_of_the_device() {
        for text in ["ab", ""] {
            let mut window = Window::new();
            let frame = window.frame(text);
            let is_new = |window: &mut Window| {
                let drawn = window.renderer.render(&frame, &window.viewport, false);
                let drawn = drawn.expect("a frame");
                assert!(drawn.capture.is_none());
                drawn.is_new
            };
            assert!(is_new(&mut window));
            assert!(!is_new(&mut window));
            let device = Rc::clone(&window.renderer.device);
            window.renderer.change_device(device);
            assert!(is_new(&mut window));
            assert!(!is_new(&mut window));
        }
    }

    #[test]
    fn a_window_takes_its_new_size_with_every_device() {
        let mut window = Window::new();
        window.draw("a");
        for (width, height) in [(200, 60), (320, 120)] {
            window.renderer.resize(width, height);
            let drawn = window.draw("a");
            assert_eq!(
                (drawn.width, drawn.height),
                (width as usize, height as usize)
            );
            // The buffers fit the next frame, too.
            let target = |window: &Window| {
                let surface = window.renderer.surface.as_ref().expect("a surface");
                surface.target.as_ref().expect("a target").as_raw()
            };
            let fitting = target(&window);
            window.draw("b");
            assert_eq!(target(&window), fitting);
            // A window that is only a title bar keeps the last size.
            window.renderer.resize(width, 0);
            assert_eq!(window.renderer.size, (width, height));
            window
                .renderer
                .change_device(Rc::clone(&window.renderer.device));
            let drawn = window.draw("a");
            assert_eq!(
                (drawn.width, drawn.height),
                (width as usize, height as usize)
            );
        }
        // Between two devices there are no buffers to fit.
        window
            .renderer
            .change_device(Rc::clone(&window.renderer.device));
        window.renderer.resize(150, 50);
        assert_eq!(window.draw("a").width, 150);
    }

    #[test]
    fn a_window_that_grows_shows_the_ground_where_no_frame_reaches_yet() {
        let mut window = Window::new();
        let mut frame = window.frame("ab");
        for color in [Color::rgb(255, 0, 51), Color::rgb(30, 31, 34)] {
            frame.background = color;
            for (width, is_changing) in [(300, false), (320, false), (320, true)] {
                window.renderer.resize(width, 100);
                if is_changing {
                    let device = Rc::clone(&window.renderer.device);
                    window.renderer.change_device(device);
                }
                let drawn = window.renderer.render(&frame, &window.viewport, true);
                assert!(drawn.expect("a frame").is_new);
                let surface = window.renderer.surface.as_ref().expect("a surface");
                // SAFETY: a call without conditions.
                let around = unsafe { surface.swap_chain.GetBackgroundColor() }.expect("a colour");
                assert_eq!([around.r, around.g, around.b, around.a], color.to_f32());
            }
        }
    }

    #[test]
    fn a_size_that_comes_back_before_the_next_frame_changes_nothing() {
        let mut window = Window::new();
        let frame = window.frame("ab");
        let mut is_new = |width: u32| {
            window.renderer.resize(width, 100);
            let drawn = window.renderer.render(&frame, &window.viewport, false);
            drawn.expect("a frame").is_new
        };
        assert!(is_new(300));
        assert!(is_new(320));
        assert!(!is_new(320));
        window.renderer.resize(400, 200);
        window.renderer.resize(320, 100);
        let drawn = window.renderer.render(&frame, &window.viewport, false);
        assert!(!drawn.expect("a frame").is_new);
        // SAFETY: a call without conditions.
        let buffers = unsafe {
            let surface = window.renderer.surface.as_ref().expect("a surface");
            surface.swap_chain.GetDesc1().expect("a description")
        };
        assert_eq!((buffers.Width, buffers.Height), (320, 100));
    }

    #[test]
    fn a_window_at_rest_finds_out_that_its_device_is_lost() {
        let mut window = Window::new();
        let frame = window.frame("ab");
        window.draw("ab");
        // The software device stays, because nothing comes after it.
        assert!(!window.renderer.give_up());
        assert!(!window.renderer.is_lost());
        window.draw("ab");
        window.renderer.device.give_up();
        assert!(window.renderer.is_lost());
        let drawn = window.renderer.render(&frame, &window.viewport, false);
        assert!(drawn.is_err());
        let device = Rc::new(Device::software().expect("a device"));
        window.renderer.change_device(device);
        window.draw("ab");
        // A window that cannot draw says so for all that have the same device.
        if let Ok(device) = Device::hardware() {
            let device = Rc::new(device);
            window.renderer.change_device(Rc::clone(&device));
            assert!(!window.renderer.is_lost());
            assert!(window.renderer.give_up());
            assert!(device.is_lost());
        }
    }
}
