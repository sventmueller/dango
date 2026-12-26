//! The pipelines that draw with a depth buffer: the 3D objects (F223) and the surface the terminal shows on in 3D (F224).

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSError, NSString};
use objc2_metal::{
    MTLCompareFunction, MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLLibrary, MTLPixelFormat,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState,
};

/// The shader of both.
pub(crate) const SHADER: &str = include_str!("objects.metal");

/// A pipeline that draws with a depth buffer, and its depth test.
pub(crate) type DepthPipeline = (
    Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    Retained<ProtocolObject<dyn MTLDepthStencilState>>,
);

/// Why terminals draw without Metal, or without a part of it; for the system log.
#[derive(Debug)]
pub(crate) enum GpuError {
    NoDevice,
    NoQueue,
    /// Metal refused the shader or the pipeline, in its words.
    Refused(String),
    NoDepthTest,
    MissingFunction(&'static str),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoDevice => f.write_str("no Metal device"),
            GpuError::NoQueue => f.write_str("no command queue"),
            GpuError::Refused(why) => f.write_str(why),
            GpuError::NoDepthTest => f.write_str("no depth test"),
            GpuError::MissingFunction(name) => write!(f, "the shader lacks {name}"),
        }
    }
}

impl From<Retained<NSError>> for GpuError {
    fn from(error: Retained<NSError>) -> GpuError {
        GpuError::Refused(error.localizedDescription().to_string())
    }
}

/// The pipeline of the objects' pass on `device`.
pub(crate) fn objects(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Result<DepthPipeline, GpuError> {
    let library = crate::archive::library(device, archive, SHADER, &["object_vertex", "object_fragment"])?;
    let function = |name: &'static str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .ok_or(GpuError::MissingFunction(name))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setVertexFunction(Some(&*function("object_vertex")?));
    descriptor.setFragmentFunction(Some(&*function("object_fragment")?));
    descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    // SAFETY: Every pipeline descriptor has colour attachment 0.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    attachment.setBlendingEnabled(true);
    attachment.setSourceRGBBlendFactor(objc2_metal::MTLBlendFactor::One);
    attachment.setDestinationRGBBlendFactor(objc2_metal::MTLBlendFactor::OneMinusSourceAlpha);
    attachment.setSourceAlphaBlendFactor(objc2_metal::MTLBlendFactor::One);
    attachment.setDestinationAlphaBlendFactor(objc2_metal::MTLBlendFactor::OneMinusSourceAlpha);
    let pipeline = crate::archive::pipeline(device, archive, &descriptor)?;
    let depth = MTLDepthStencilDescriptor::new();
    depth.setDepthCompareFunction(MTLCompareFunction::Less);
    depth.setDepthWriteEnabled(true);
    let state = device
        .newDepthStencilStateWithDescriptor(&depth)
        .ok_or(GpuError::NoDepthTest)?;
    Ok((pipeline, state))
}

/// The pipeline that lays a frame's picture on the surface, on `device`.
pub(crate) fn surface(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Result<DepthPipeline, GpuError> {
    let names = ["surface_vertex", "surface_fragment"];
    let library = crate::archive::library(device, archive, SHADER, &names)?;
    let function = |name: &'static str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .ok_or(GpuError::MissingFunction(name))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setVertexFunction(Some(&*function("surface_vertex")?));
    descriptor.setFragmentFunction(Some(&*function("surface_fragment")?));
    descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    // SAFETY: Every pipeline descriptor has colour attachment 0.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    let pipeline = crate::archive::pipeline(device, archive, &descriptor)?;
    let depth = MTLDepthStencilDescriptor::new();
    depth.setDepthCompareFunction(MTLCompareFunction::Less);
    depth.setDepthWriteEnabled(true);
    let state = device
        .newDepthStencilStateWithDescriptor(&depth)
        .ok_or(GpuError::NoDepthTest)?;
    Ok((pipeline, state))
}
