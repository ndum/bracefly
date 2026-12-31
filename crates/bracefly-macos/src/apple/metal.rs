//! Metal, which draws the frames, and the layers of Core Animation, which show them.

use std::ffi::c_void;
use std::ptr::NonNull;

use super::*;

structures! {
    MTLClearColor = "?" {
        red: f64,
        green: f64,
        blue: f64,
        alpha: f64,
    }
    MTLOrigin = "?" {
        x: NSUInteger,
        y: NSUInteger,
        z: NSUInteger,
    }
    MTLRegion = "?" {
        origin: MTLOrigin,
        size: MTLSize,
    }
    MTLSize = "?" {
        width: NSUInteger,
        height: NSUInteger,
        depth: NSUInteger,
    }
}

numbers! {
    MTLBlendFactor(NSUInteger) {
        One = 1,
        SourceAlpha = 4,
        OneMinusSourceAlpha = 5,
    }
    MTLBlendOperation(NSUInteger) {
        Add = 0,
    }
    MTLLanguageVersion(NSUInteger) {
        Version4_0 = 4 << 16,
    }
    MTLLoadAction(NSUInteger) {
        Clear = 2,
    }
    MTLPixelFormat(NSUInteger) {
        R8Unorm = 10,
        RGBA8Unorm = 70,
        BGRA8Unorm = 80,
    }
    MTLPrimitiveType(NSUInteger) {
        TriangleStrip = 4,
    }
    MTLStoreAction(NSUInteger) {
        Store = 1,
    }
}

flags! {
    MTLResourceOptions(NSUInteger) {
        StorageModeShared = 0,
    }
    MTLTextureUsage(NSUInteger) {
        ShaderRead = 1,
    }
}

#[cfg_attr(target_os = "macos", link(name = "Metal", kind = "framework"))]
unsafe extern "C-unwind" {
    /// The graphics that the system prefers. The answer belongs to the caller.
    pub(crate) safe fn MTLCreateSystemDefaultDevice() -> Option<Retained<MTLDevice>>;
}

// Its classes come through the runtime, and no function is needed.
#[cfg_attr(target_os = "macos", link(name = "QuartzCore", kind = "framework"))]
unsafe extern "C-unwind" {}

classes! {
    CALayer: NSObject {
        - setContentsScale(scale: f64);
        - setOpaque(yes: bool);
    }

    CAMetalLayer: CALayer {
        + new() -> Retained<Self>;
        - nextDrawable() -> Option<Retained<CAMetalDrawable>>;
        - setColorspace(space: Option<&CGColorSpace>);
        - setDevice(device: Option<&MTLDevice>);
        - setDrawableSize(size: CGSize);
        - setFramebufferOnly(yes: bool);
        - setPixelFormat(format: MTLPixelFormat);
        - setPresentsWithTransaction(yes: bool);
    }

    CATransaction: NSObject {
        + flush();
    }

    MTLCompileOptions: NSObject {
        + new() -> Retained<Self>;
        - setLanguageVersion(version: MTLLanguageVersion);
    }

    MTLRenderPassColorAttachmentDescriptor: NSObject {
        - setClearColor(color: MTLClearColor);
        - setLoadAction(action: MTLLoadAction);
        - setStoreAction(action: MTLStoreAction);
        - setTexture(texture: Option<&MTLTexture>);
    }

    MTLRenderPassColorAttachmentDescriptorArray: NSObject {
        /// The index is one of the eight.
        - unsafe objectAtIndexedSubscript(index: NSUInteger)
            -> Retained<MTLRenderPassColorAttachmentDescriptor>;
    }

    MTLRenderPassDescriptor: NSObject {
        + renderPassDescriptor() -> Retained<MTLRenderPassDescriptor>;
        - colorAttachments() -> Retained<MTLRenderPassColorAttachmentDescriptorArray>;
    }

    MTLRenderPipelineColorAttachmentDescriptor: NSObject {
        - setAlphaBlendOperation(operation: MTLBlendOperation);
        - setBlendingEnabled(yes: bool);
        - setDestinationAlphaBlendFactor(factor: MTLBlendFactor);
        - setDestinationRGBBlendFactor(factor: MTLBlendFactor);
        - setPixelFormat(format: MTLPixelFormat);
        - setRgbBlendOperation(operation: MTLBlendOperation);
        - setSourceAlphaBlendFactor(factor: MTLBlendFactor);
        - setSourceRGBBlendFactor(factor: MTLBlendFactor);
    }

    MTLRenderPipelineColorAttachmentDescriptorArray: NSObject {
        /// The index is one of the eight.
        - unsafe objectAtIndexedSubscript(index: NSUInteger)
            -> Retained<MTLRenderPipelineColorAttachmentDescriptor>;
    }

    MTLRenderPipelineDescriptor: NSObject {
        + new() -> Retained<Self>;
        - colorAttachments() -> Retained<MTLRenderPipelineColorAttachmentDescriptorArray>;
        - setFragmentFunction(function: Option<&MTLFunction>);
        - setVertexFunction(function: Option<&MTLFunction>);
    }

    MTLTextureDescriptor: NSObject {
        + texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            format: MTLPixelFormat,
            width: NSUInteger,
            height: NSUInteger,
            has_mipmaps: bool,
        ) -> Retained<MTLTextureDescriptor>;
        - setUsage(usage: MTLTextureUsage);
    }

    CAMetalDrawable: MTLDrawable, protocol {
        - texture() -> Retained<MTLTexture>;
    }

    MTLBlitCommandEncoder: MTLCommandEncoder, protocol {
        /// The pixels are ones of the texture, and the buffer has room for them.
        - unsafe copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
            texture: &MTLTexture,
            slice: NSUInteger,
            level: NSUInteger,
            origin: MTLOrigin,
            size: MTLSize,
            buffer: &MTLBuffer,
            offset: NSUInteger,
            bytes_per_row: NSUInteger,
            bytes_per_image: NSUInteger,
        );
    }

    MTLBuffer: AnyObject, protocol {
        - contents() -> NonNull<c_void>;
    }

    MTLCommandBuffer: AnyObject, protocol {
        - blitCommandEncoder() -> Option<Retained<MTLBlitCommandEncoder>>;
        - commit();
        - presentDrawable(drawable: &MTLDrawable);
        - renderCommandEncoderWithDescriptor(pass: &MTLRenderPassDescriptor)
            -> Option<Retained<MTLRenderCommandEncoder>>;
        - waitUntilCompleted();
        - waitUntilScheduled();
    }

    MTLCommandEncoder: AnyObject, protocol {
        - endEncoding();
    }

    MTLCommandQueue: AnyObject, protocol {
        - commandBuffer() -> Option<Retained<MTLCommandBuffer>>;
    }

    MTLDevice: AnyObject, protocol {
        - name() -> Retained<NSString>;
        - newBufferWithLength_options(length: NSUInteger, options: MTLResourceOptions)
            -> Option<Retained<MTLBuffer>>;
        - newCommandQueue() -> Option<Retained<MTLCommandQueue>>;
        - newLibraryWithSource_options_error(
            source: &NSString,
            options: Option<&MTLCompileOptions>,
        ) => Retained<MTLLibrary>;
        - newRenderPipelineStateWithDescriptor_error(description: &MTLRenderPipelineDescriptor)
            => Retained<MTLRenderPipelineState>;
        - newTextureWithDescriptor(description: &MTLTextureDescriptor)
            -> Option<Retained<MTLTexture>>;
    }

    MTLDrawable: AnyObject, protocol {
        - present();
    }

    MTLFunction: AnyObject, protocol {}

    MTLLibrary: AnyObject, protocol {
        - newFunctionWithName(name: &NSString) -> Option<Retained<MTLFunction>>;
    }

    MTLRenderCommandEncoder: MTLCommandEncoder, protocol {
        /// What the shader reads for that is bound.
        - unsafe drawPrimitives_vertexStart_vertexCount_instanceCount(
            kind: MTLPrimitiveType,
            start: NSUInteger,
            count: NSUInteger,
            instances: NSUInteger,
        );
        - unsafe setFragmentTexture_atIndex(texture: Option<&MTLTexture>, index: NSUInteger);
        - setRenderPipelineState(state: &MTLRenderPipelineState);
        - unsafe setVertexBuffer_offset_atIndex(
            buffer: Option<&MTLBuffer>,
            offset: NSUInteger,
            index: NSUInteger,
        );
        /// The call copies the bytes.
        - unsafe setVertexBytes_length_atIndex(
            bytes: NonNull<c_void>,
            length: NSUInteger,
            index: NSUInteger,
        );
    }

    MTLRenderPipelineState: AnyObject, protocol {}

    MTLTexture: AnyObject, protocol {
        - height() -> NSUInteger;
        /// The bytes are as many as the region has pixels, and nothing reads that meanwhile.
        - unsafe replaceRegion_mipmapLevel_withBytes_bytesPerRow(
            region: MTLRegion,
            level: NSUInteger,
            bytes: NonNull<c_void>,
            bytes_per_row: NSUInteger,
        );
        - width() -> NSUInteger;
    }
}

// SAFETY: the documentation of Metal says that any thread may use it.
unsafe impl Send for MTLDevice {}
// SAFETY: the same.
unsafe impl Sync for MTLDevice {}
// SAFETY: the same, because it does not change any more.
unsafe impl Send for MTLRenderPipelineState {}
// SAFETY: the same.
unsafe impl Sync for MTLRenderPipelineState {}
