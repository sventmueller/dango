//! Passes that always end: Metal stops the whole app when a command encoder is released before its `endEncoding`, as
//! an early return or a panic between the two would leave it.

use std::ops::Deref;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
};

/// A render command encoder that ends its encoding when it is dropped.
pub(crate) struct Encoding(Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>);

impl Encoding {
    /// Begins the pass `pass` in `buffer`; none when Metal makes no encoder.
    pub(crate) fn begin(
        buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        pass: &MTLRenderPassDescriptor,
    ) -> Option<Encoding> {
        buffer.renderCommandEncoderWithDescriptor(pass).map(Encoding)
    }
}

impl Deref for Encoding {
    type Target = ProtocolObject<dyn MTLRenderCommandEncoder>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for Encoding {
    fn drop(&mut self) {
        self.0.endEncoding();
    }
}

/// A blit command encoder that ends its encoding when it is dropped.
pub(crate) struct Blit(Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>);

impl Blit {
    /// Begins a blit pass in `buffer`; none when Metal makes no encoder.
    pub(crate) fn begin(buffer: &ProtocolObject<dyn MTLCommandBuffer>) -> Option<Blit> {
        buffer.blitCommandEncoder().map(Blit)
    }
}

impl Deref for Blit {
    type Target = ProtocolObject<dyn MTLBlitCommandEncoder>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for Blit {
    fn drop(&mut self) {
        self.0.endEncoding();
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use objc2_metal::{
        MTLCommandBufferStatus, MTLDevice, MTLLoadAction, MTLPixelFormat, MTLStoreAction, MTLTexture,
        MTLTextureDescriptor, MTLTextureUsage,
    };

    use super::*;

    fn pass(target: &ProtocolObject<dyn MTLTexture>) -> Retained<MTLRenderPassDescriptor> {
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: Every render pass descriptor has colour attachment 0.
        let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        attachment.setTexture(Some(target));
        attachment.setLoadAction(MTLLoadAction::Clear);
        attachment.setStoreAction(MTLStoreAction::Store);
        pass
    }

    fn left_early(buffer: &ProtocolObject<dyn MTLCommandBuffer>, pass: &MTLRenderPassDescriptor) -> Option<()> {
        let _encoding = Encoding::begin(buffer, pass)?;
        let vertices: Option<()> = None;
        vertices?;
        Some(())
    }

    #[test]
    fn a_pass_left_early_or_by_a_panic_still_ends_and_its_frame_completes() {
        let Some(gpu) = crate::gpu::shared() else {
            return;
        };
        // SAFETY: A plain two-dimensional texture without mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                8,
                8,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        let target = gpu.device().newTextureWithDescriptor(&descriptor).unwrap();
        let pass = pass(&target);
        let buffer = gpu.command_buffer().unwrap();
        // The pool releases the encoders here, where Metal would stop the test over one that did not end.
        objc2::rc::autoreleasepool(|_| {
            assert_eq!(left_early(&buffer, &pass), None);
            let panicked = catch_unwind(AssertUnwindSafe(|| {
                let _encoding = Encoding::begin(&buffer, &pass).unwrap();
                panic!("between the start of the pass and its end");
            }));
            assert!(panicked.is_err());
            drop(Encoding::begin(&buffer, &pass).unwrap());
            let blit_left_early = || -> Option<()> {
                let _blit = Blit::begin(&buffer)?;
                None
            };
            assert_eq!(blit_left_early(), None);
            let panicked = catch_unwind(AssertUnwindSafe(|| {
                let _blit = Blit::begin(&buffer).unwrap();
                panic!("between the start of the copies and their end");
            }));
            assert!(panicked.is_err());
        });
        buffer.commit();
        buffer.waitUntilCompleted();
        assert_eq!(buffer.status(), MTLCommandBufferStatus::Completed);
    }
}
