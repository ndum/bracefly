//! Direct3D 11 with its swap chains.

use super::*;

constants! {
    HRESULT {
        DXGI_ERROR_DEVICE_REMOVED = HRESULT(0x887A_0005_u32.cast_signed()),
    }
    u32 {
        D3D11_SDK_VERSION = 7,
    }
}

numbers! {
    D3D_DRIVER_TYPE(i32) {
        D3D_DRIVER_TYPE_HARDWARE = 1,
        D3D_DRIVER_TYPE_WARP = 5,
    }
    D3D11_BIND_FLAG(i32) {
        D3D11_BIND_CONSTANT_BUFFER = 0x04,
        D3D11_BIND_SHADER_RESOURCE = 0x08,
        D3D11_BIND_VERTEX_BUFFER = 0x01,
    }
    D3D11_CREATE_DEVICE_FLAG(u32) {}
    DXGI_PRESENT(u32) {}
    DXGI_SWAP_CHAIN_FLAG(i32) {
        DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT = 64,
    }
    DXGI_FORMAT(i32) {
        DXGI_FORMAT_B8G8R8A8_UNORM = 87,
        DXGI_FORMAT_R32G32B32A32_FLOAT = 2,
        DXGI_FORMAT_R8G8B8A8_UNORM = 28,
        DXGI_FORMAT_R8_UNORM = 61,
        DXGI_FORMAT_UNKNOWN = 0,
    }
    DXGI_ALPHA_MODE(i32) {
        DXGI_ALPHA_MODE_IGNORE = 3,
    }
    DXGI_USAGE(u32) {
        DXGI_USAGE_RENDER_TARGET_OUTPUT = 0x20,
    }
    DXGI_SWAP_EFFECT(i32) {
        DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL = 3,
    }
    DXGI_MWA_FLAGS(u32) {
        DXGI_MWA_NO_ALT_ENTER = 2,
    }
    DXGI_SCALING(i32) {
        DXGI_SCALING_NONE = 1,
    }
    DXGI_ADAPTER_FLAG(i32) {
        DXGI_ADAPTER_FLAG_SOFTWARE = 2,
    }
    D3D11_MAP(i32) {
        D3D11_MAP_READ = 1,
        D3D11_MAP_WRITE_DISCARD = 4,
    }
    D3D_PRIMITIVE_TOPOLOGY(i32) {
        D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP = 5,
    }
    D3D11_USAGE(i32) {
        D3D11_USAGE_DEFAULT = 0,
        D3D11_USAGE_DYNAMIC = 2,
        D3D11_USAGE_STAGING = 3,
    }
    D3D11_CULL_MODE(i32) {
        D3D11_CULL_NONE = 1,
    }
    D3D11_FILL_MODE(i32) {
        D3D11_FILL_SOLID = 3,
    }
    D3D11_INPUT_CLASSIFICATION(i32) {
        D3D11_INPUT_PER_INSTANCE_DATA = 1,
    }
    D3D11_CPU_ACCESS_FLAG(i32) {
        D3D11_CPU_ACCESS_READ = 0x0002_0000,
        D3D11_CPU_ACCESS_WRITE = 0x0001_0000,
    }
    D3D11_COLOR_WRITE_ENABLE(i32) {
        D3D11_COLOR_WRITE_ENABLE_ALL = 15,
    }
    D3D11_BLEND(i32) {
        D3D11_BLEND_INV_SRC_ALPHA = 6,
        D3D11_BLEND_ONE = 2,
        D3D11_BLEND_SRC_ALPHA = 5,
    }
    D3D11_BLEND_OP(i32) {
        D3D11_BLEND_OP_ADD = 1,
    }
    D3D_FEATURE_LEVEL(i32) {
        D3D_FEATURE_LEVEL_10_0 = 0xA000,
        D3D_FEATURE_LEVEL_10_1 = 0xA100,
        D3D_FEATURE_LEVEL_11_0 = 0xB000,
    }
}

structures! {
    D3D11_BLEND_DESC {
        AlphaToCoverageEnable: BOOL,
        IndependentBlendEnable: BOOL,
        RenderTarget: [D3D11_RENDER_TARGET_BLEND_DESC; 8],
    }
    D3D11_BOX {
        left: u32,
        top: u32,
        front: u32,
        right: u32,
        bottom: u32,
        back: u32,
    }
    D3D11_BUFFER_DESC {
        ByteWidth: u32,
        Usage: D3D11_USAGE,
        BindFlags: u32,
        CPUAccessFlags: u32,
        MiscFlags: u32,
        StructureByteStride: u32,
    }
    D3D11_INPUT_ELEMENT_DESC {
        SemanticName: *const c_char,
        SemanticIndex: u32,
        Format: DXGI_FORMAT,
        InputSlot: u32,
        AlignedByteOffset: u32,
        InputSlotClass: D3D11_INPUT_CLASSIFICATION,
        InstanceDataStepRate: u32,
    }
    D3D11_MAPPED_SUBRESOURCE {
        pData: *mut c_void,
        RowPitch: u32,
        DepthPitch: u32,
    }
    D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_MODE,
        CullMode: D3D11_CULL_MODE,
        FrontCounterClockwise: BOOL,
        DepthBias: i32,
        DepthBiasClamp: f32,
        SlopeScaledDepthBias: f32,
        DepthClipEnable: BOOL,
        ScissorEnable: BOOL,
        MultisampleEnable: BOOL,
        AntialiasedLineEnable: BOOL,
    }
    D3D11_TEXTURE2D_DESC {
        Width: u32,
        Height: u32,
        MipLevels: u32,
        ArraySize: u32,
        Format: DXGI_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC,
        Usage: D3D11_USAGE,
        BindFlags: u32,
        CPUAccessFlags: u32,
        MiscFlags: u32,
    }
    D3D11_VIEWPORT {
        TopLeftX: f32,
        TopLeftY: f32,
        Width: f32,
        Height: f32,
        MinDepth: f32,
        MaxDepth: f32,
    }
    DXGI_ADAPTER_DESC1 {
        Description: [u16; 128],
        VendorId: u32,
        DeviceId: u32,
        SubSysId: u32,
        Revision: u32,
        DedicatedVideoMemory: usize,
        DedicatedSystemMemory: usize,
        SharedSystemMemory: usize,
        AdapterLuid: [u32; 2],
        Flags: u32,
    }
    DXGI_PRESENT_PARAMETERS {
        DirtyRectsCount: u32,
        pDirtyRects: *mut RECT,
        pScrollRect: *mut RECT,
        pScrollOffset: *mut POINT,
    }
    DXGI_RGBA {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    }
    DXGI_SWAP_CHAIN_DESC1 {
        Width: u32,
        Height: u32,
        Format: DXGI_FORMAT,
        Stereo: BOOL,
        SampleDesc: DXGI_SAMPLE_DESC,
        BufferUsage: DXGI_USAGE,
        BufferCount: u32,
        Scaling: DXGI_SCALING,
        SwapEffect: DXGI_SWAP_EFFECT,
        AlphaMode: DXGI_ALPHA_MODE,
        Flags: u32,
    }
    DXGI_SAMPLE_DESC {
        Count: u32,
        Quality: u32,
    }
    D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: BOOL,
        SrcBlend: D3D11_BLEND,
        DestBlend: D3D11_BLEND,
        BlendOp: D3D11_BLEND_OP,
        SrcBlendAlpha: D3D11_BLEND,
        DestBlendAlpha: D3D11_BLEND,
        BlendOpAlpha: D3D11_BLEND_OP,
        RenderTargetWriteMask: u8,
    }
}

functions! {
    "d3d11.dll" {
        fn D3D11CreateDevice(
            adapter: Option<&IDXGIAdapter>, driver: D3D_DRIVER_TYPE, library: HMODULE,
            flags: D3D11_CREATE_DEVICE_FLAG, levels: &[D3D_FEATURE_LEVEL], version: u32,
            device: *mut Option<ID3D11Device>, level: Option<*mut D3D_FEATURE_LEVEL>,
            context: *mut Option<ID3D11DeviceContext>,
        ) as (
            adapter.pass() => *mut c_void, driver => D3D_DRIVER_TYPE, library => HMODULE,
            flags => D3D11_CREATE_DEVICE_FLAG, levels.as_ptr() => *const D3D_FEATURE_LEVEL,
            count(levels) => u32, version => u32, device => *mut Option<ID3D11Device>,
            level.pass() => *mut D3D_FEATURE_LEVEL, context => *mut Option<ID3D11DeviceContext>,
        ) -> HRESULT as Result<()>;
    }
}

interfaces! {
    ID3D11Device: IUnknown = 0xdb6f6ddb_ac77_4e88_8253_819df9bbf140 {
        3 fn CreateBuffer(
            about: *const D3D11_BUFFER_DESC, data: Option<*const c_void>,
        ) => ID3D11Buffer;
        5 fn CreateTexture2D(
            about: *const D3D11_TEXTURE2D_DESC, data: Option<*const c_void>,
        ) => ID3D11Texture2D;
        7 fn CreateShaderResourceView(
            resource: &ID3D11Resource, about: Option<*const c_void>,
        ) => ID3D11ShaderResourceView;
        9 fn CreateRenderTargetView(
            resource: &ID3D11Resource, about: Option<*const c_void>,
        ) => ID3D11RenderTargetView;
        11 fn CreateInputLayout(elements: &[D3D11_INPUT_ELEMENT_DESC], shader: &[u8]) as (
                elements.as_ptr() => *const D3D11_INPUT_ELEMENT_DESC, count(elements) => u32,
                shader.as_ptr() => *const u8, shader.len() => usize,
            ) => ID3D11InputLayout;
        12 fn CreateVertexShader(shader: &[u8]) as (
                shader.as_ptr() => *const u8, shader.len() => usize, null_mut() => *mut c_void,
            ) => ID3D11VertexShader;
        15 fn CreatePixelShader(shader: &[u8]) as (
                shader.as_ptr() => *const u8, shader.len() => usize, null_mut() => *mut c_void,
            ) => ID3D11PixelShader;
        20 fn CreateBlendState(about: *const D3D11_BLEND_DESC) => ID3D11BlendState;
        22 fn CreateRasterizerState(
            about: *const D3D11_RASTERIZER_DESC,
        ) => ID3D11RasterizerState;
        39 fn GetDeviceRemovedReason() -> HRESULT as Result<()>;
    }
    ID3D11DeviceContext: IUnknown = 0xc0bfa96c_e089_44fb_8eaf_26f8796190da {
        7 fn VSSetConstantBuffers(first: u32, buffers: &[Option<ID3D11Buffer>]) as (
                first => u32, count(buffers) => u32,
                buffers.as_ptr() => *const Option<ID3D11Buffer>,
            );
        8 fn PSSetShaderResources(first: u32, views: &[Option<ID3D11ShaderResourceView>]) as (
                first => u32, count(views) => u32,
                views.as_ptr() => *const Option<ID3D11ShaderResourceView>,
            );
        9 fn PSSetShader(shader: &ID3D11PixelShader)
            as (shader.as_raw() => *mut c_void, null() => *const c_void, 0 => u32);
        11 fn VSSetShader(shader: &ID3D11VertexShader)
            as (shader.as_raw() => *mut c_void, null() => *const c_void, 0 => u32);
        14 fn Map(
            resource: &ID3D11Resource, part: u32, how: D3D11_MAP, flags: u32,
        ) => D3D11_MAPPED_SUBRESOURCE;
        15 fn Unmap(resource: &ID3D11Resource, part: u32);
        17 fn IASetInputLayout(layout: &ID3D11InputLayout);
        18 fn IASetVertexBuffers(
            first: u32, count: u32, buffers: *const Option<ID3D11Buffer>, strides: *const u32,
            offsets: *const u32,
        );
        21 fn DrawInstanced(
            corners: u32, instances: u32, first_corner: u32, first_instance: u32,
        );
        24 fn IASetPrimitiveTopology(topology: D3D_PRIMITIVE_TOPOLOGY);
        33 fn OMSetRenderTargets(views: &[Option<ID3D11RenderTargetView>]) as (
                count(views) => u32, views.as_ptr() => *const Option<ID3D11RenderTargetView>,
                null_mut() => *mut c_void,
            );
        35 fn OMSetBlendState(
            state: &ID3D11BlendState, factor: Option<*const [f32; 4]>, mask: u32,
        );
        43 fn RSSetState(state: &ID3D11RasterizerState);
        44 fn RSSetViewports(areas: &[D3D11_VIEWPORT])
            as (count(areas) => u32, areas.as_ptr() => *const D3D11_VIEWPORT);
        47 fn CopyResource(target: &ID3D11Resource, source: &ID3D11Resource);
        48 fn UpdateSubresource(
            target: &ID3D11Resource, part: u32, area: Option<*const D3D11_BOX>,
            data: *const c_void, row: u32, layer: u32,
        );
        50 fn ClearRenderTargetView(view: &ID3D11RenderTargetView, color: *const [f32; 4]);
        #[cfg(test)]
        73 fn PSGetShaderResources(
            first: u32, views: &mut [Option<ID3D11ShaderResourceView>],
        ) as (
            first => u32, count(views) => u32,
            views.as_mut_ptr() => *mut Option<ID3D11ShaderResourceView>,
        );
        110 fn ClearState();
        111 fn Flush();
    }
    ID3D11Resource: IUnknown = 0xdc8e63f3_d12b_4952_b47b_5e45026a862d {}
    ID3D11Buffer: ID3D11Resource = 0x48570b85_d1ee_4fcd_a250_eb350722b037 {}
    ID3D11Texture2D: ID3D11Resource = 0x6f15aaf2_d208_4e89_9ab4_489535d34f9c {
        10 fn GetDesc(about: *mut D3D11_TEXTURE2D_DESC);
    }
    ID3D11BlendState: IUnknown = 0x75b68faa_347d_4159_8f45_a0640f01cd9a {}
    ID3D11InputLayout: IUnknown = 0xe4819ddc_4cf0_4025_bd26_5de82a3e07b7 {}
    ID3D11PixelShader: IUnknown = 0xea82e40d_51dc_4f33_93d4_db7c9125ae8c {}
    ID3D11RasterizerState: IUnknown = 0x9bb4ab81_ab1a_4d8f_b506_fc04200b6ee7 {}
    ID3D11RenderTargetView: IUnknown = 0xdfdba067_0b8d_4865_875b_d7b4516cc164 {}
    ID3D11ShaderResourceView: IUnknown = 0xb0e06fe0_8192_4e1a_b1ca_36d7414710b2 {}
    ID3D11VertexShader: IUnknown = 0x3b301d64_d678_4289_8897_22f8928b72f3 {}
    IDXGIObject: IUnknown = 0xaec22fb8_76f3_4639_9be0_28eb43a67a2e {}
    IDXGIAdapter: IDXGIObject = 0x2411e7e1_12ac_4ccf_bd14_9798e8534dc0 {
        6 fn GetParent() as (&IDXGIFactory2::ID => *const GUID) => IDXGIFactory2;
    }
    IDXGIAdapter1: IDXGIAdapter = 0x29038f61_3839_4626_91fd_086879011a05 {
        10 fn GetDesc1() => DXGI_ADAPTER_DESC1;
    }
    IDXGIDevice: IDXGIObject = 0x54ec77fa_1377_44e6_8c32_88fd5f44c84c {
        7 fn GetAdapter() => IDXGIAdapter;
    }
    IDXGIFactory2: IDXGIObject = 0x50c83a1c_e072_4c48_87b0_3630fa36a6d0 {
        8 fn MakeWindowAssociation(
            window: HWND, flags: DXGI_MWA_FLAGS,
        ) -> HRESULT as Result<()>;
        15 fn CreateSwapChainForHwnd(
            device: &IUnknown, window: HWND, about: *const DXGI_SWAP_CHAIN_DESC1,
            full_screen: Option<*const c_void>, output: Option<&IUnknown>,
        ) => IDXGISwapChain1;
    }
    IDXGISwapChain1: IDXGIObject = 0x790a45f7_0d42_4876_983a_0a55cfe6f4aa {
        9 fn GetBuffer(place: u32)
            as (place => u32, &ID3D11Texture2D::ID => *const GUID) => ID3D11Texture2D;
        13 fn ResizeBuffers(
            count: u32, width: u32, height: u32, format: DXGI_FORMAT,
            flags: DXGI_SWAP_CHAIN_FLAG,
        ) -> HRESULT as Result<()>;
        #[cfg(test)]
        18 fn GetDesc1() => DXGI_SWAP_CHAIN_DESC1;
        22 fn Present1(
            interval: u32, flags: DXGI_PRESENT, about: *const DXGI_PRESENT_PARAMETERS,
        ) -> HRESULT as Result<()>;
        25 fn SetBackgroundColor(color: *const DXGI_RGBA) -> HRESULT as Result<()>;
        #[cfg(test)]
        26 fn GetBackgroundColor() => DXGI_RGBA;
    }
    IDXGISwapChain2: IDXGISwapChain1 = 0xa8be2ac4_199f_4946_b331_79599fb98de7 {
        31 fn SetMaximumFrameLatency(frames: u32) -> HRESULT as Result<()>;
        33 fn GetFrameLatencyWaitableObject() -> HANDLE;
    }
}
