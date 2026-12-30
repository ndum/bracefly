//! The graphics devices of the editor.
//!
//! All windows draw with the same device of Direct3D 11. The first frames come
//! from WARP, the software device of Windows, which is ready within a few
//! milliseconds, while the driver of a graphics card takes many times as long
//! for the hardware device. A thread makes that one as soon as the first frames
//! show, and the windows change to it once none of them has drawn anything new
//! for a moment. Without a hardware device WARP stays, and when one is lost, as
//! while its driver is updated, WARP draws until there is a new one.
//!
//! A device draws quads from two small shaders that fxc compiled at build time.

use crate::size;
use std::cell::{Cell, RefCell};
use std::os::windows::io::AsRawHandle;
use std::rc::{Rc, Weak};
use std::thread::JoinHandle;
use std::time::Instant;

use bracefly_core::render::{GlyphBitmap, GlyphTextures, Instance, Pixels};
use windows::Win32::Foundation::{E_FAIL, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_FLAG, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BIND_VERTEX_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA, D3D11_BOX, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE,
    D3D11_CREATE_DEVICE_FLAG, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_INPUT_ELEMENT_DESC,
    D3D11_INPUT_PER_INSTANCE_DATA, D3D11_MAP_READ, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11InputLayout, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIDevice,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{Error, Interface, Result, s};

const VERTEX_SHADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quad_vs.cso"));
const PIXEL_SHADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quad_ps.cso"));

/// For how many milliseconds no window may have drawn anything new before they
/// change to the hardware device, which holds them for a few: the keys of a
/// fluent typist and the notches of a wheel that turns lie closer together. The
/// driver of a new device finishes its own work meanwhile.
const REST: u32 = 200;

/// How many hardware devices may be lost before the software device stays: a
/// driver that fails again and again stops the whole screen each time.
const MOST_LOSSES: u32 = 3;

/// For how many milliseconds at most the end of the program waits for a driver
/// that is still making the hardware device.
const LONGEST_WAIT: u32 = 2000;

/// A texture with glyphs and what the pixel shader reads it through.
pub(crate) type Texture = (ID3D11Texture2D, ID3D11ShaderResourceView);

/// The textures of a window that hold its glyphs: those that take the colour of
/// the text, none before the first frame, and those with colours of their own,
/// none before the first of them shows.
pub(crate) type Textures = [Option<Texture>; 2];

/// The textures of a window on the device that it draws with.
pub(crate) struct AtlasTextures<'a> {
    pub(crate) device: &'a Device,
    pub(crate) textures: &'a mut Textures,
}

impl AtlasTextures<'_> {
    /// The texture for `pixels`.
    const fn of(&mut self, pixels: Pixels) -> &mut Option<Texture> {
        let [coverage, color] = self.textures;
        match pixels {
            Pixels::Coverage => coverage,
            Pixels::Color => color,
        }
    }
}

impl GlyphTextures for AtlasTextures<'_> {
    type Error = Error;

    fn resize(&mut self, pixels: Pixels, side: u32) -> Result<()> {
        let format = match pixels {
            Pixels::Coverage => DXGI_FORMAT_R8_UNORM,
            Pixels::Color => DXGI_FORMAT_R8G8B8A8_UNORM,
        };
        let texture = self
            .device
            .texture((side, side), format, D3D11_BIND_SHADER_RESOURCE)?;
        let mut view = None;
        // SAFETY: the texture belongs to the device.
        unsafe {
            self.device
                .device
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
        }
        *self.of(pixels) = Some((texture, required(view)?));
        Ok(())
    }

    fn upload(&mut self, x: u32, y: u32, bitmap: &GlyphBitmap) -> Result<()> {
        let Some((texture, _)) = self.of(bitmap.pixels).clone() else {
            return Ok(());
        };
        let region = D3D11_BOX {
            left: x,
            top: y,
            front: 0,
            right: x + bitmap.width,
            bottom: y + bitmap.height,
            back: 1,
        };
        // SAFETY: the bitmap holds rows of `width` pixels of the kind that the
        // texture has, which fit into the region of the atlas.
        unsafe {
            self.device.context.UpdateSubresource(
                &texture,
                0,
                Some(&raw const region),
                bitmap.data.as_ptr().cast(),
                bitmap.width * bitmap.pixels.bytes(),
                0,
            );
        }
        Ok(())
    }
}

/// What a device draws in one go: quads over a background.
pub(crate) struct Picture<'a> {
    pub(crate) target: &'a ID3D11RenderTargetView,
    /// The width and the height of the target, in pixels.
    pub(crate) size: (u32, u32),
    /// Red, green, blue and alpha, from zero to one.
    pub(crate) background: [f32; 4],
    pub(crate) instances: &'a [Instance],
    pub(crate) textures: &'a Textures,
}

/// The pixels of a texture.
pub(crate) struct Capture {
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Rows of red, green, blue and alpha.
    pub(crate) rgba: Vec<u8>,
}

/// A device of Direct3D 11 with all that does not belong to one window: the
/// shaders, the states and the buffers that each picture fills anew.
pub(crate) struct Device {
    pub(crate) device: ID3D11Device,
    pub(crate) context: ID3D11DeviceContext,
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    input_layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    /// The size of the picture, for the vertex shader.
    viewport: ID3D11Buffer,
    /// The instances of the picture, and for how many there is room.
    instances: RefCell<Option<(ID3D11Buffer, usize)>>,
    /// Whether the processor draws instead of a graphics card.
    pub(crate) is_software: bool,
    /// Whether a window could not draw with it.
    is_given_up: Cell<bool>,
}

impl Device {
    /// The software device of Windows, WARP.
    pub(crate) fn software() -> Result<Self> {
        Self::new(D3D_DRIVER_TYPE_WARP)
    }

    /// The device of the graphics card.
    pub(crate) fn hardware() -> Result<Self> {
        Self::new(D3D_DRIVER_TYPE_HARDWARE).and_then(Self::of_a_card)
    }

    /// The device, unless the processor draws what a graphics card should.
    fn of_a_card(self) -> Result<Self> {
        if self.is_software {
            return Err(Error::new(E_FAIL, "there is no graphics card"));
        }
        Ok(self)
    }

    fn new(driver: D3D_DRIVER_TYPE) -> Result<Self> {
        let levels = [
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let (mut device, mut context) = (None, None);
        // SAFETY: the places for the device and its context live for the call.
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let device: ID3D11Device = required(device)?;
        // SAFETY: every call receives interfaces and descriptions that live for
        // the call.
        unsafe {
            let adapter = device.cast::<IDXGIDevice>()?.GetAdapter()?;
            let description = adapter.cast::<IDXGIAdapter1>()?.GetDesc1()?;
            crate::facts::draws_with(&description, is_software(&description));

            let mut vertex_shader = None;
            device.CreateVertexShader(VERTEX_SHADER, None, Some(&raw mut vertex_shader))?;
            let mut pixel_shader = None;
            device.CreatePixelShader(PIXEL_SHADER, None, Some(&raw mut pixel_shader))?;
            let elements = [
                instance_element(s!("RECT"), 0),
                instance_element(s!("COLOR"), 16),
                instance_element(s!("ATLAS"), 32),
            ];
            let mut input_layout = None;
            device.CreateInputLayout(&elements, VERTEX_SHADER, Some(&raw mut input_layout))?;

            let mut blend_description = D3D11_BLEND_DESC::default();
            let target = &mut blend_description.RenderTarget[0];
            target.BlendEnable = true.into();
            target.SrcBlend = D3D11_BLEND_SRC_ALPHA;
            target.DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
            target.BlendOp = D3D11_BLEND_OP_ADD;
            target.SrcBlendAlpha = D3D11_BLEND_ONE;
            target.DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
            target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
            #[expect(clippy::cast_possible_truncation, reason = "a flag for each color")]
            let all = D3D11_COLOR_WRITE_ENABLE_ALL.0.cast_unsigned() as u8;
            target.RenderTargetWriteMask = all;
            let mut blend = None;
            device.CreateBlendState(&raw const blend_description, Some(&raw mut blend))?;

            let rasterizer_description = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            };
            let mut rasterizer = None;
            device.CreateRasterizerState(
                &raw const rasterizer_description,
                Some(&raw mut rasterizer),
            )?;

            Ok(Self {
                context: required(context)?,
                vertex_shader: required(vertex_shader)?,
                pixel_shader: required(pixel_shader)?,
                input_layout: required(input_layout)?,
                blend: required(blend)?,
                rasterizer: required(rasterizer)?,
                viewport: dynamic_buffer(&device, 16, D3D11_BIND_CONSTANT_BUFFER)?,
                instances: RefCell::new(None),
                is_software: is_software(&description),
                is_given_up: Cell::new(false),
                device,
            })
        }
    }

    /// Whether the device is of no use any more: its driver ended it or is
    /// gone, or a window could not draw with it.
    pub(crate) fn is_lost(&self) -> bool {
        // SAFETY: a plain query.
        self.is_given_up.get() || unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }

    /// Makes the device count as lost, because a window cannot draw with it.
    pub(crate) fn give_up(&self) {
        self.is_given_up.set(true);
    }

    /// An empty texture of `width` by `height` pixels in `format` for `usage`.
    fn texture(
        &self,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        usage: D3D11_BIND_FLAG,
    ) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: usage.0.cast_unsigned(),
            ..Default::default()
        };
        let mut texture = None;
        // SAFETY: the description lives for the call.
        unsafe {
            self.device
                .CreateTexture2D(&raw const description, None, Some(&raw mut texture))?;
        }
        required(texture)
    }

    /// What draws into `texture`.
    pub(crate) fn target(&self, texture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut target = None;
        // SAFETY: the texture belongs to the device.
        unsafe {
            self.device
                .CreateRenderTargetView(texture, None, Some(&raw mut target))?;
        }
        required(target)
    }

    /// Draws `picture`.
    pub(crate) fn draw(&self, picture: &Picture<'_>) -> Result<()> {
        let instances = picture.instances;
        let buffer = self.instance_buffer(instances.len())?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "window sizes are far below 2^24"
        )]
        let (width, height) = (picture.size.0 as f32, picture.size.1 as f32);
        // SAFETY: the mapped buffers are written within their sizes and
        // unmapped before drawing; every other call gets interfaces and
        // descriptions that live for the call.
        unsafe {
            let context = &self.context;
            write_buffer(context, &self.viewport, &[width, height, 0.0, 0.0])?;
            if !instances.is_empty() {
                write_buffer(context, &buffer, instances)?;
            }
            context.OMSetRenderTargets(Some(&[Some(picture.target.clone())]), None);
            context.ClearRenderTargetView(picture.target, &picture.background);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width,
                Height: height,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            context.RSSetState(&self.rasterizer);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.IASetInputLayout(&self.input_layout);
            let stride = size::<Instance>();
            let offset = 0;
            let vertex_buffer = Some(buffer);
            context.IASetVertexBuffers(
                0,
                1,
                Some(&raw const vertex_buffer),
                Some(&raw const stride),
                Some(&raw const offset),
            );
            context.VSSetShader(&self.vertex_shader, None);
            context.VSSetConstantBuffers(0, Some(&[Some(self.viewport.clone())]));
            context.PSSetShader(&self.pixel_shader, None);
            let views = picture
                .textures
                .each_ref()
                .map(|texture| texture.as_ref().map(|(_, view)| view.clone()));
            context.PSSetShaderResources(0, Some(&views));
            context.DrawInstanced(4, u32::try_from(instances.len()).unwrap_or(u32::MAX), 0, 0);
        }
        Ok(())
    }

    /// The pixels of `texture`, which holds blue, green, red and alpha.
    pub(crate) fn read(&self, texture: &ID3D11Texture2D) -> Result<Capture> {
        // SAFETY: the copy has the size and format of the texture, and the
        // mapped rows are read within their pitch.
        unsafe {
            let mut description = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&raw mut description);
            description.Usage = D3D11_USAGE_STAGING;
            description.BindFlags = 0;
            description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0.cast_unsigned();
            description.MiscFlags = 0;
            let mut staging = None;
            self.device
                .CreateTexture2D(&raw const description, None, Some(&raw mut staging))?;
            let staging: ID3D11Texture2D = required(staging)?;
            self.context.CopyResource(&staging, texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let (width, height) = (description.Width as usize, description.Height as usize);
            let mut rgba = Vec::with_capacity(width * height * 4);
            for row in 0..height {
                let line = std::slice::from_raw_parts(
                    mapped
                        .pData
                        .cast::<u8>()
                        .add(row * mapped.RowPitch as usize),
                    width * 4,
                );
                for [blue, green, red, _] in line.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[*red, *green, *blue, 255]);
                }
            }
            self.context.Unmap(&staging, 0);
            Ok(Capture {
                width,
                height,
                rgba,
            })
        }
    }

    /// The buffer for the instances, grown to hold at least `count` of them.
    fn instance_buffer(&self, count: usize) -> Result<ID3D11Buffer> {
        let mut instances = self.instances.borrow_mut();
        if let Some((buffer, capacity)) = &*instances
            && *capacity >= count
        {
            return Ok(buffer.clone());
        }
        let capacity = count.max(1024).next_power_of_two();
        let size = capacity * size_of::<Instance>();
        let buffer = dynamic_buffer(&self.device, size, D3D11_BIND_VERTEX_BUFFER)?;
        *instances = Some((buffer.clone(), capacity));
        Ok(buffer)
    }
}

/// Whether the adapter with `description` draws with the processor: the one of
/// WARP, which says so, or the one that stands in while no driver of the
/// graphics card works, which has the same numbers.
fn is_software(description: &DXGI_ADAPTER_DESC1) -> bool {
    /// The numbers of the Microsoft Basic Render Driver.
    const BASIC: (u32, u32) = (0x1414, 0x008C);
    let says_so = description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0;
    says_so || (description.VendorId, description.DeviceId) == BASIC
}

fn instance_element(name: windows::core::PCSTR, offset: u32) -> D3D11_INPUT_ELEMENT_DESC {
    D3D11_INPUT_ELEMENT_DESC {
        SemanticName: name,
        SemanticIndex: 0,
        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
        InputSlot: 0,
        AlignedByteOffset: offset,
        InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
        InstanceDataStepRate: 1,
    }
}

/// A created interface, or an error if the call that should have created it
/// left it empty.
pub(crate) fn required<T>(interface: Option<T>) -> Result<T> {
    interface.ok_or_else(|| Error::from(E_FAIL))
}

/// A buffer of `size` bytes for `usage` that the processor fills anew for each
/// picture.
fn dynamic_buffer(
    device: &ID3D11Device,
    size: usize,
    usage: D3D11_BIND_FLAG,
) -> Result<ID3D11Buffer> {
    let description = D3D11_BUFFER_DESC {
        ByteWidth: u32::try_from(size).map_err(|_| Error::from(E_FAIL))?,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: usage.0.cast_unsigned(),
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0.cast_unsigned(),
        ..Default::default()
    };
    let mut buffer = None;
    // SAFETY: the description lives for the call.
    unsafe {
        device.CreateBuffer(&raw const description, None, Some(&raw mut buffer))?;
    }
    required(buffer)
}

/// Copies `data` into a dynamic buffer, discarding its old content.
///
/// # Safety
///
/// `buffer` must be a dynamic buffer of `context`'s device that holds at
/// least `size_of_val(data)` bytes.
unsafe fn write_buffer<T: Copy>(
    context: &ID3D11DeviceContext,
    buffer: &ID3D11Buffer,
    data: &[T],
) -> Result<()> {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: the caller guarantees the size; the copy stays within it.
    unsafe {
        context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped))?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), mapped.pData.cast::<T>(), data.len());
        context.Unmap(buffer, 0);
    }
    Ok(())
}

/// How far the hardware device is.
enum Hardware {
    /// Nobody asked for it, because the first frames do not show yet.
    Unasked,
    /// A thread makes it.
    Asked(JoinHandle<Result<Device>>),
    /// It is ready: the windows draw with it or are about to.
    Ready(Rc<Device>),
    /// There is none.
    Missing,
}

/// The devices of the editor.
struct Devices {
    /// The software device, as long as a window draws with it.
    software: Weak<Device>,
    hardware: Hardware,
    /// How often the hardware device was lost.
    losses: u32,
    /// Makes the hardware device.
    make: fn() -> Result<Device>,
    /// Whether the first frames wait for it, in a check.
    is_first: bool,
}

impl Default for Devices {
    /// The devices at the start. For a check `BRACEFLY_DEVICE` names the only
    /// one that draws, `software` or `hardware`.
    fn default() -> Self {
        let only = std::env::var("BRACEFLY_DEVICE").unwrap_or_default();
        Self {
            software: Weak::new(),
            hardware: Hardware::Unasked,
            losses: 0,
            make: if only == "software" {
                || Err(Error::new(E_FAIL, "BRACEFLY_DEVICE asks for software"))
            } else {
                Device::hardware
            },
            is_first: only == "hardware",
        }
    }
}

impl Devices {
    /// The device that the windows draw with from now on: the hardware device
    /// when it is ready and not lost, or else the software device.
    ///
    /// # Errors
    ///
    /// If Windows makes neither device.
    fn current(&mut self) -> Result<Rc<Device>> {
        if self.is_first && matches!(self.hardware, Hardware::Unasked) {
            self.hardware = Hardware::from((self.make)());
        }
        if let Hardware::Ready(device) = &self.hardware {
            if !device.is_lost() {
                return Ok(Rc::clone(device));
            }
            // The next step asks for a new one.
            self.losses += 1;
            self.hardware = if self.losses < MOST_LOSSES {
                Hardware::Unasked
            } else {
                Hardware::Missing
            };
        }
        if let Some(device) = self.software.upgrade() {
            return Ok(device);
        }
        match Device::software() {
            Ok(device) => {
                let device = Rc::new(device);
                self.software = Rc::downgrade(&device);
                Ok(device)
            }
            // The other way round where Windows does not give WARP.
            Err(error) if self.losses < MOST_LOSSES => {
                let device = Rc::new((self.make)().map_err(|_| error)?);
                self.hardware = Hardware::Ready(Rc::clone(&device));
                Ok(device)
            }
            Err(error) => Err(error),
        }
    }

    /// Takes the hardware device from the thread that makes it, for which it
    /// waits.
    fn receive(&mut self) {
        self.hardware = match std::mem::replace(&mut self.hardware, Hardware::Missing) {
            Hardware::Asked(thread) => thread.join().map_or(Hardware::Missing, Hardware::from),
            other => other,
        };
    }

    /// For how many milliseconds nothing new may be drawn before the next
    /// [`step`](Self::step) to the hardware device; `None` when there is
    /// nothing to do.
    fn pause(&mut self) -> Option<u32> {
        if matches!(&self.hardware, Hardware::Asked(thread) if thread.is_finished()) {
            self.receive();
        }
        match self.hardware {
            // As soon as every window has shown its first frame.
            Hardware::Unasked => Some(0),
            Hardware::Ready(_) => Some(REST),
            Hardware::Asked(_) | Hardware::Missing => None,
        }
    }

    /// The next step to the hardware device: a thread begins to make it, which
    /// calls `tell` when it is done, or the windows change to it, for which
    /// this returns true.
    fn step(&mut self, tell: fn()) -> bool {
        if matches!(self.hardware, Hardware::Unasked) {
            let make = self.make;
            self.hardware = Hardware::Asked(std::thread::spawn(move || {
                let start = Instant::now();
                let device = make();
                if is_traced() {
                    let time = start.elapsed().as_micros();
                    bracefly_core::report!("bracefly: hardware device made in {time} µs");
                }
                tell();
                device
            }));
        }
        matches!(self.hardware, Hardware::Ready(_))
    }

    /// Asks for a hardware device again where there was none.
    fn look_again(&mut self) {
        if matches!(self.hardware, Hardware::Missing) && self.losses < MOST_LOSSES {
            self.hardware = Hardware::Unasked;
        }
    }
}

impl From<Result<Device>> for Hardware {
    fn from(made: Result<Device>) -> Self {
        match made {
            Ok(device) => Self::Ready(Rc::new(device)),
            Err(error) => {
                bracefly_core::report!(
                    "bracefly: no hardware device for Direct3D 11; drawing with WARP: {error}"
                );
                Self::Missing
            }
        }
    }
}

thread_local! {
    /// The devices of the windows, all on the thread of the windows.
    static DEVICES: RefCell<Devices> = RefCell::default();
}

/// Whether to report on the standard error what is drawn and with which device
/// (`BRACEFLY_TRACE`), for checks.
pub(crate) fn is_traced() -> bool {
    std::env::var_os("BRACEFLY_TRACE").is_some()
}

/// The device that the windows draw with from now on.
///
/// # Errors
///
/// If Windows makes no device at all.
pub(crate) fn current() -> Result<Rc<Device>> {
    DEVICES.with_borrow_mut(Devices::current)
}

/// Takes the hardware device from the thread of [`step`], which has just told
/// that it is done.
pub(crate) fn receive() {
    DEVICES.with_borrow_mut(Devices::receive);
}

/// For how many milliseconds nothing new may be drawn before the next [`step`];
/// `None` when there is nothing to do.
pub(crate) fn pause() -> Option<u32> {
    DEVICES.with_borrow_mut(Devices::pause)
}

/// The next step to the hardware device, once the windows are at rest: a thread
/// begins to make it and calls `tell` when it is done, or it is ready and this
/// returns true, for the windows to change to the device of [`current`].
pub(crate) fn step(tell: fn()) -> bool {
    DEVICES.with_borrow_mut(|devices| devices.step(tell))
}

/// Looks for a hardware device again if there was none, because the screen
/// changed, as when a driver is back.
pub(crate) fn look_again() {
    DEVICES.with_borrow_mut(Devices::look_again);
}

/// Lets go of the devices at the end of the program. When a thread still makes
/// one, it waits for that, but no longer than [`LONGEST_WAIT`], so that the
/// program does not end in the middle of the driver's work.
pub(crate) fn end() {
    if let Hardware::Asked(thread) = DEVICES.take().hardware {
        // SAFETY: the handle of the thread, which lives as long as `thread`.
        unsafe {
            WaitForSingleObject(HANDLE(thread.as_raw_handle()), LONGEST_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    //! With a second software device in place of the hardware device, which
    //! some machines do not have.

    use std::rc::{Rc, Weak};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use bracefly_core::render::{GlyphBitmap, GlyphTextures, Instance, Pixels};
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1;
    use windows::core::{Error, Result};

    use super::{
        AtlasTextures, DEVICES, Device, Devices, Hardware, Picture, REST, Textures, is_software,
    };

    /// The devices at the start, with `make` for the hardware device.
    fn devices(make: fn() -> Result<Device>) -> Devices {
        Devices {
            software: Weak::new(),
            hardware: Hardware::Unasked,
            losses: 0,
            make,
            is_first: false,
        }
    }

    /// Asks `devices` for the hardware device and waits until it is made.
    fn ask(devices: &mut Devices) {
        assert_eq!(devices.pause(), Some(0));
        assert!(!devices.step(|| {}));
        devices.receive();
    }

    #[test]
    fn the_software_device_draws_until_the_other_one_is_made() {
        static HAS_TOLD: AtomicU32 = AtomicU32::new(0);
        static IS_FREE: AtomicBool = AtomicBool::new(false);
        let mut devices = devices(|| {
            // Not for ever, for a window that waits for this thread.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !IS_FREE.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::yield_now();
            }
            Device::software()
        });
        let first = devices.current().expect("a device");
        assert!(first.is_software);
        // Every window has the same one.
        assert!(Rc::ptr_eq(&first, &devices.current().expect("a device")));
        // Once the first frames show, a thread makes the other one, only one
        // however often the windows are at rest.
        let tell = || {
            HAS_TOLD.fetch_add(1, Ordering::SeqCst);
        };
        assert_eq!(devices.pause(), Some(0));
        assert!(!devices.step(tell));
        assert_eq!(devices.pause(), None, "nothing to wait for");
        assert!(!devices.step(tell));
        assert!(Rc::ptr_eq(&first, &devices.current().expect("a device")));
        IS_FREE.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(10);
        while devices.pause().is_none() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(HAS_TOLD.load(Ordering::SeqCst), 1);
        // It is ready: the windows change at the next moment of rest.
        assert_eq!(devices.pause(), Some(REST));
        // What the thread told arrives only now and changes nothing.
        devices.receive();
        assert_eq!(devices.pause(), Some(REST));
        assert!(devices.step(tell));
        let second = devices.current().expect("a device");
        assert!(!Rc::ptr_eq(&first, &second));
        assert!(Rc::ptr_eq(&second, &devices.current().expect("a device")));
        // Nothing keeps the software device but the windows that draw with it.
        drop(first);
        assert!(devices.software.upgrade().is_none());
        assert_eq!(HAS_TOLD.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_software_device_stays_where_there_is_no_other_one() {
        static IS_THERE: AtomicBool = AtomicBool::new(false);
        let mut devices = devices(|| {
            if IS_THERE.load(Ordering::SeqCst) {
                Device::software()
            } else {
                Err(Error::from(E_FAIL))
            }
        });
        let first = devices.current().expect("a device");
        ask(&mut devices);
        assert_eq!(devices.pause(), None);
        assert!(!devices.step(|| {}));
        assert!(Rc::ptr_eq(&first, &devices.current().expect("a device")));
        // The screen changes: a driver may be there now.
        IS_THERE.store(true, Ordering::SeqCst);
        devices.look_again();
        ask(&mut devices);
        assert_eq!(devices.pause(), Some(REST));
        assert!(!Rc::ptr_eq(&first, &devices.current().expect("a device")));
        // Another change of the screen has nothing to look for.
        devices.look_again();
        assert_eq!(devices.pause(), Some(REST));
    }

    #[test]
    fn a_lost_device_gives_way_and_comes_back_but_not_for_ever() {
        let mut devices = devices(Device::software);
        let software = devices.current().expect("a device");
        for left in [2, 1, 0] {
            ask(&mut devices);
            let hardware = devices.current().expect("a device");
            assert!(!hardware.is_lost());
            hardware.give_up();
            assert!(hardware.is_lost());
            let next = devices.current().expect("a device");
            assert!(Rc::ptr_eq(&next, &software), "{left}");
            // It counts once, however many windows ask.
            devices.current().expect("a device");
            assert_eq!(devices.pause().is_some(), left > 0, "{left}");
        }
        assert!(!devices.step(|| {}));
        devices.look_again();
        assert_eq!(devices.pause(), None);
    }

    #[test]
    fn a_driver_that_fails_ends_only_its_thread() {
        let mut devices = devices(|| panic!("a driver that fails, for a test"));
        ask(&mut devices);
        assert_eq!(devices.pause(), None);
        assert!(devices.current().expect("a device").is_software);
    }

    #[test]
    fn a_check_can_have_the_other_device_for_the_first_frame() {
        let mut devices = Devices {
            is_first: true,
            ..devices(Device::software)
        };
        let first = devices.current().expect("a device");
        assert!(matches!(&devices.hardware, Hardware::Ready(device) if Rc::ptr_eq(device, &first)));
    }

    #[test]
    fn the_program_ends_after_the_thread() {
        static IS_DONE: AtomicBool = AtomicBool::new(false);
        super::end();
        DEVICES.set(devices(|| {
            std::thread::sleep(Duration::from_millis(50));
            IS_DONE.store(true, Ordering::SeqCst);
            Err(Error::from(E_FAIL))
        }));
        assert!(!super::step(|| {}));
        super::end();
        assert!(IS_DONE.load(Ordering::SeqCst));
        assert_eq!(super::pause(), Some(0), "all is let go");
    }

    /// The pixels that `device` draws, one of each kind: the background, a
    /// filled quad, one that covers the ground with its colour, and one with
    /// colours of its own.
    fn picture_of(device: &Device) -> Result<Vec<u8>> {
        let mut textures = Textures::default();
        let mut atlases = AtlasTextures {
            device,
            textures: &mut textures,
        };
        // Two by two pixels, of which only the last one is drawn.
        for (pixels, last) in [
            (Pixels::Coverage, [255].as_slice()),
            (Pixels::Color, &[255, 255, 0, 255]),
        ] {
            atlases.resize(pixels, 2)?;
            let bitmap = GlyphBitmap {
                left: 0,
                top: 0,
                width: 2,
                height: 2,
                pixels,
                data: [vec![0; 3 * last.len()], last.to_vec()].concat(),
            };
            atlases.upload(0, 0, &bitmap)?;
        }
        let pixel = |x, color, atlas| Instance {
            rect: [x, 0.0, 1.0, 1.0],
            color,
            atlas,
        };
        let red = [1.0, 0.0, 0.0, 1.0];
        let size = (4, 1);
        let texture = device.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
        device.draw(&Picture {
            target: &device.target(&texture)?,
            size,
            background: [0.0, 0.0, 1.0, 1.0],
            instances: &[
                pixel(1.0, [0.0, 1.0, 0.0, 1.0], [0.0; 4]),
                pixel(2.0, red, [1.0, 1.0, 1.0, 1.0]),
                pixel(3.0, red, [1.0, 1.0, 1.0, -1.0]),
            ],
            textures: &textures,
        })?;
        Ok(device.read(&texture)?.rgba)
    }

    #[test]
    fn a_device_draws_every_kind_of_quad() {
        let expected = [
            [0, 0, 255, 255],
            [0, 255, 0, 255],
            [255, 0, 0, 255],
            [255, 255, 0, 255],
        ];
        let device = Device::software().expect("the software device");
        assert!(device.is_software);
        let drawn = picture_of(&device).expect("a picture");
        assert_eq!(drawn, expected.as_flattened());
        assert!(device.of_a_card().is_err());
        // A hardware device is one of a graphics card, where there is one.
        if let Ok(device) = Device::hardware() {
            assert!(!device.is_software);
            let drawn = picture_of(&device).expect("a picture");
            assert_eq!(drawn, expected.as_flattened());
        }
    }

    #[test]
    fn the_driver_that_stands_in_is_no_graphics_card() {
        let adapter = |vendor, device, flags| DXGI_ADAPTER_DESC1 {
            VendorId: vendor,
            DeviceId: device,
            Flags: flags,
            ..Default::default()
        };
        assert!(!is_software(&adapter(0x10DE, 0x2684, 0)));
        assert!(!is_software(&adapter(0x1414, 0x2684, 0)));
        // A remote session has a flag of its own.
        assert!(!is_software(&adapter(0x10DE, 0x2684, 1)));
        assert!(is_software(&adapter(0x10DE, 0x2684, 2)));
        assert!(is_software(&adapter(0x1414, 0x008C, 0)));
    }
}
