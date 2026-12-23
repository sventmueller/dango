//! The pipelines that draw with a depth buffer: the 3D objects (F223) and the surface the terminal shows on in 3D (F224).

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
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

/// The pipeline of the objects' pass on `device`; none where Metal refused it.
pub(crate) fn objects(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Option<DepthPipeline> {
    let library = crate::archive::library(device, archive, SHADER, &["object_vertex", "object_fragment"]).ok()?;
    let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name));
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
    let pipeline = crate::archive::pipeline(device, archive, &descriptor).ok()?;
    let depth = MTLDepthStencilDescriptor::new();
    depth.setDepthCompareFunction(MTLCompareFunction::Less);
    depth.setDepthWriteEnabled(true);
    let state = device.newDepthStencilStateWithDescriptor(&depth)?;
    Some((pipeline, state))
}

/// The pipeline that lays a frame's picture on the surface, on `device`; none where Metal refused it.
pub(crate) fn surface(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Option<DepthPipeline> {
    let names = ["surface_vertex", "surface_fragment"];
    let library = crate::archive::library(device, archive, SHADER, &names).ok()?;
    let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name));
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setVertexFunction(Some(&*function("surface_vertex")?));
    descriptor.setFragmentFunction(Some(&*function("surface_fragment")?));
    descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    // SAFETY: Every pipeline descriptor has colour attachment 0.
    let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    let pipeline = crate::archive::pipeline(device, archive, &descriptor).ok()?;
    let depth = MTLDepthStencilDescriptor::new();
    depth.setDepthCompareFunction(MTLCompareFunction::Less);
    depth.setDepthWriteEnabled(true);
    let state = device.newDepthStencilStateWithDescriptor(&depth)?;
    Some((pipeline, state))
}
