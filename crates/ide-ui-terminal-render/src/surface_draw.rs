//! Drawing the terminal in 3D (F224): the frame drawn as always into a picture, then the picture on the surface of
//! `surface` through the camera, with Metal and a depth buffer, or with Core Graphics, one triangle at a time from
//! the farthest, each an affine piece of the picture.

use std::ptr::NonNull;

use ide_terminal::Rgb;
use ide_terminal::ratty::{Camera, CameraKind};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCompareFunction, MTLDepthStencilDescriptor, MTLDevice, MTLIndexType,
    MTLLibrary, MTLLoadAction, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLResourceOptions, MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor,
    MTLTextureUsage,
};

use crate::surface;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// The surface's mesh on the GPU, for one kind and picture size.
struct Mesh {
    kind: CameraKind,
    size: (usize, usize),
    vertices: Buffer,
    indices: Buffer,
    count: usize,
}

/// What a view keeps for showing its terminal in 3D while it does.
#[derive(Default)]
pub(crate) struct SurfaceLayer {
    picture: Option<Texture>,
    depth: Option<Texture>,
    mesh: Option<Mesh>,
    unused: crate::release::Unused,
}

impl std::fmt::Debug for SurfaceLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SurfaceLayer")
            .field("mesh", &self.mesh.is_some())
            .finish()
    }
}

impl SurfaceLayer {
    /// The texture of `width` × `height` pixels the frame is drawn into while the terminal shows in 3D.
    pub(crate) fn picture(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        width: usize,
        height: usize,
    ) -> Option<Texture> {
        if let Some(found) = self
            .picture
            .as_ref()
            .filter(|t| t.width() == width && t.height() == height)
        {
            return Some(found.clone());
        }
        self.picture = texture(
            device,
            MTLPixelFormat::BGRA8Unorm,
            (width, height),
            MTLTextureUsage(MTLTextureUsage::RenderTarget.0 | MTLTextureUsage::ShaderRead.0),
        );
        self.picture.clone()
    }

    /// Draws `picture` on the surface `camera` names into `target`, cleared to `clear`.
    pub(crate) fn encode(
        &mut self,
        gpu: &crate::gpu::Gpu,
        buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        (target, picture): (&ProtocolObject<dyn MTLTexture>, &ProtocolObject<dyn MTLTexture>),
        camera: &Camera,
        clear: Rgb,
    ) {
        let device = gpu.device();
        let (width, height) = (target.width(), target.height());
        let Some((pipeline, depth_state)) = gpu.surface_pipeline() else {
            return;
        };
        if self
            .depth
            .as_ref()
            .is_none_or(|d| d.width() != width || d.height() != height)
        {
            self.depth = texture(
                device,
                MTLPixelFormat::Depth32Float,
                (width, height),
                MTLTextureUsage::RenderTarget,
            );
        }
        let Some(depth) = self.depth.clone() else { return };
        let size = (picture.width(), picture.height());
        if self
            .mesh
            .as_ref()
            .is_none_or(|mesh| mesh.kind != camera.kind || mesh.size != size)
        {
            self.mesh = upload(device, camera.kind, size);
        }
        let Some(mesh) = &self.mesh else { return };
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: Every render pass descriptor has colour attachment 0.
        let colour = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        colour.setTexture(Some(target));
        colour.setLoadAction(MTLLoadAction::Clear);
        colour.setStoreAction(MTLStoreAction::Store);
        let channel = |v: u8| f64::from(v) / 255.0;
        colour.setClearColor(MTLClearColor {
            red: channel(clear.r),
            green: channel(clear.g),
            blue: channel(clear.b),
            alpha: 1.0,
        });
        let attachment = pass.depthAttachment();
        attachment.setTexture(Some(&depth));
        attachment.setLoadAction(MTLLoadAction::Clear);
        attachment.setStoreAction(MTLStoreAction::DontCare);
        attachment.setClearDepth(1.0);
        let Some(encoder) = crate::encoding::Encoding::begin(buffer, &pass) else {
            return;
        };
        encoder.setRenderPipelineState(pipeline);
        encoder.setDepthStencilState(Some(depth_state));
        #[expect(clippy::cast_precision_loss, reason = "a drawable's size")]
        let matrix = surface::camera_matrix(camera, (size.0 as f32, size.1 as f32), (width as f32, height as f32));
        // SAFETY: Buffer 0 holds the mesh's vertices, the matrix is copied by Metal before the call returns, and the
        // indices are `count` u32s.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&mesh.vertices), 0, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&matrix).cast(), size_of_val(&matrix), 1);
            encoder.setFragmentTexture_atIndex(Some(picture), 0);
            encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(
                MTLPrimitiveType::Triangle,
                mesh.count,
                MTLIndexType::UInt32,
                &mesh.indices,
                0,
            );
        }
    }

    /// A frame drawn at `now` showed the terminal in 3D or flat; whether what the layer keeps for 3D waits to go.
    pub(crate) fn shown(&mut self, in_3d: bool, now: std::time::Instant) -> bool {
        self.unused.frame(in_3d, now) && (self.picture.is_some() || self.depth.is_some() || self.mesh.is_some())
    }

    /// Lets go of the picture, the depth buffer and the mesh once frames showed the terminal flat for a while.
    pub(crate) fn sweep(&mut self, now: std::time::Instant) {
        if self.unused.expired(now) {
            self.picture = None;
            self.depth = None;
            self.mesh = None;
        }
    }
}

/// The pipeline that lays a frame's picture on the surface, on `device`; none where Metal refused it.
pub(crate) fn pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Option<crate::gpu::DepthPipeline> {
    let names = ["surface_vertex", "surface_fragment"];
    let library = crate::archive::library(device, archive, crate::objects::SHADER, &names).ok()?;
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

fn texture(
    device: &ProtocolObject<dyn MTLDevice>,
    format: MTLPixelFormat,
    (width, height): (usize, usize),
    usage: MTLTextureUsage,
) -> Option<Texture> {
    // SAFETY: A plain two-dimensional texture without mipmaps.
    let descriptor = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            format,
            width.max(1),
            height.max(1),
            false,
        )
    };
    descriptor.setUsage(usage);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device.newTextureWithDescriptor(&descriptor)
}

fn upload(device: &ProtocolObject<dyn MTLDevice>, kind: CameraKind, (width, height): (usize, usize)) -> Option<Mesh> {
    #[expect(clippy::cast_precision_loss, reason = "a drawable's size")]
    let (points, indices) = surface::mesh(kind, width as f32, height as f32);
    let buffer = |bytes: &[u8]| {
        // SAFETY: The pointer and length are those of `bytes`, which Metal copies into the new buffer.
        unsafe {
            device.newBufferWithBytes_length_options(
                NonNull::new(bytes.as_ptr().cast_mut().cast())?,
                bytes.len().max(1),
                MTLResourceOptions::StorageModeShared,
            )
        }
    };
    // SAFETY: `SurfacePoint` is plain floats laid out as C does, which is what the shader reads.
    let vertices = unsafe { std::slice::from_raw_parts(points.as_ptr().cast::<u8>(), size_of_val(points.as_slice())) };
    let index_bytes: Vec<u8> = indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
    Some(Mesh {
        kind,
        size: (width, height),
        vertices: buffer(vertices)?,
        indices: buffer(&index_bytes)?,
        count: indices.len(),
    })
}

/// Draws `screen` in 3D into `ctx`, a flipped context in points: the frame as it shows flat, laid on the surface.
pub(crate) fn draw_3d(
    ctx: &CGContext,
    (fonts, theme): (&crate::render::Fonts, &crate::palette::Theme),
    screen: &ide_terminal::Snapshot,
    overlay: &crate::render::Overlay,
    dirty: CGRect,
) {
    crate::render::fill(ctx, screen.background, dirty);
    let m = fonts.metrics;
    let bounds = crate::render::rect(
        0.0,
        0.0,
        2.0 * crate::render::INSET_X + screen.columns as f64 * m.cell_width,
        2.0 * crate::render::INSET_Y + screen.lines as f64 * m.cell_height,
    );
    let size = (
        crate::render::clamp_to(bounds.size.width * m.scale, 8192),
        crate::render::clamp_to(bounds.size.height * m.scale, 8192),
    );
    let mut flat = screen.clone();
    flat.camera = ide_terminal::snapshot::Viewpoint::default();
    let Some(pixels) = crate::sprites::bitmap(size.0, size.1, m.scale, (0.0, 0.0), &|c| {
        crate::render::draw(c, fonts, theme, &flat, overlay, bounds);
    }) else {
        return;
    };
    draw_with_core_graphics(ctx, pixels, size, bounds, &screen.camera.0, screen.background);
}

/// Draws `pixels`, the BGRA picture of a frame `size` pixels large and `bounds` points large, on the surface of
/// `camera` into `ctx`, a flipped context in points, over `clear`.
pub(crate) fn draw_with_core_graphics(
    ctx: &CGContext,
    pixels: Vec<u8>,
    size: (usize, usize),
    bounds: CGRect,
    camera: &Camera,
    clear: Rgb,
) {
    let c = Some(ctx);
    crate::render::fill(ctx, clear, bounds);
    let Some(picture) = image(pixels, size) else { return };
    #[expect(clippy::cast_possible_truncation, reason = "points of a view, far within f32")]
    let (width, height) = (bounds.size.width as f32, bounds.size.height as f32);
    // Each triangle is drawn as an affine piece, which is exact for a plane looked at orthographically and needs
    // small pieces where the perspective or the band's curve bends it.
    let steps = match camera.kind {
        CameraKind::Persp => (48, 48),
        CameraKind::Mobius => (160, 8),
        _ => (2, 2),
    };
    let (points, indices) = surface::mesh_of(camera.kind, width, height, steps);
    let matrix = surface::camera_matrix(camera, (width, height), (width, height));
    let projected: Vec<Option<([f32; 2], f32)>> = points
        .iter()
        .map(|p| surface::project(&matrix, p.position, (width, height)))
        .collect();
    let mut triangles: Vec<(f32, [usize; 3])> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            let corners = t.map(|i| usize::try_from(i).unwrap_or(0));
            let depth: f32 = corners.iter().map(|&i| projected[i].map_or(f32::NAN, |(_, d)| d)).sum();
            (!depth.is_nan()).then_some((depth, corners))
        })
        .collect();
    triangles.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, corners) in triangles {
        let screen = corners.map(|i| projected[i].map_or([0.0; 2], |(p, _)| p).map(f64::from));
        let uv = corners.map(|i| points[i].uv.map(f64::from));
        let Some(affine) = mapping(uv, screen) else { continue };
        CGContext::save_g_state(c);
        CGContext::translate_ctm(c, bounds.origin.x, bounds.origin.y);
        CGContext::begin_path(c);
        // Slightly widened, so the seams between triangles do not show the background.
        let centre = [
            (screen[0][0] + screen[1][0] + screen[2][0]) / 3.0,
            (screen[0][1] + screen[1][1] + screen[2][1]) / 3.0,
        ];
        for (i, p) in screen.iter().enumerate() {
            let grown = [
                centre[0] + (p[0] - centre[0]) * 1.01,
                centre[1] + (p[1] - centre[1]) * 1.01,
            ];
            if i == 0 {
                CGContext::move_to_point(c, grown[0], grown[1]);
            } else {
                CGContext::add_line_to_point(c, grown[0], grown[1]);
            }
        }
        CGContext::close_path(c);
        CGContext::clip(c);
        CGContext::concat_ctm(c, affine);
        // The picture's rows run down like the view's; Core Graphics draws images upright in unflipped space.
        CGContext::translate_ctm(c, 0.0, 1.0);
        CGContext::scale_ctm(c, 1.0, -1.0);
        CGContext::draw_image(
            c,
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1.0, 1.0)),
            Some(&picture),
        );
        CGContext::restore_g_state(c);
    }
}

/// The affine map that takes the picture's `uv` corners (0 to 1 from its top left) to the `screen` corners.
fn mapping(uv: [[f64; 2]; 3], screen: [[f64; 2]; 3]) -> Option<CGAffineTransform> {
    let (du1, dv1) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]);
    let (du2, dv2) = (uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
    let det = du1 * dv2 - du2 * dv1;
    if det.abs() < 1e-12 {
        return None;
    }
    let (dx1, dy1) = (screen[1][0] - screen[0][0], screen[1][1] - screen[0][1]);
    let (dx2, dy2) = (screen[2][0] - screen[0][0], screen[2][1] - screen[0][1]);
    let a = (dx1 * dv2 - dx2 * dv1) / det;
    let c = (dx2 * du1 - dx1 * du2) / det;
    let b = (dy1 * dv2 - dy2 * dv1) / det;
    let d = (dy2 * du1 - dy1 * du2) / det;
    let tx = screen[0][0] - a * uv[0][0] - c * uv[0][1];
    let ty = screen[0][1] - b * uv[0][0] - d * uv[0][1];
    Some(CGAffineTransform { a, b, c, d, tx, ty })
}

/// A Core Graphics image of BGRA pixels with premultiplied alpha, as `sprites::bitmap` draws them.
fn image(pixels: Vec<u8>, (width, height): (usize, usize)) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    let data = objc2_core_foundation::CFData::from_bytes(&pixels);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    // SAFETY: Core Graphics exports its colour space names when it loads and never changes them.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGBitmapInfo(CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0);
    // SAFETY: The provider holds `width * 4 * height` bytes laid out as described; no decode array is passed.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            width * 4,
            Some(&space),
            info,
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

#[cfg(test)]
mod tests {
    use objc2_metal::{MTLOrigin, MTLRegion, MTLSize};

    use super::*;

    #[test]
    fn the_gpu_lays_the_picture_on_the_surface_and_clears_around_it() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let device = gpu.device();
        if !device.hasUnifiedMemory() {
            return;
        }
        let (width, height) = (400, 200);
        let mut layer = SurfaceLayer::default();
        let picture = layer.picture(device, width, height).unwrap();
        let buffer = gpu.command_buffer().unwrap();
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: Every render pass descriptor has colour attachment 0.
        let colour = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        colour.setTexture(Some(&picture));
        colour.setLoadAction(MTLLoadAction::Clear);
        colour.setStoreAction(MTLStoreAction::Store);
        colour.setClearColor(MTLClearColor {
            red: 1.0,
            green: 0.0,
            blue: 0.0,
            alpha: 1.0,
        });
        drop(crate::encoding::Encoding::begin(&buffer, &pass).unwrap());
        // SAFETY: A plain two-dimensional texture without mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                width,
                height,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        descriptor.setStorageMode(MTLStorageMode::Shared);
        let target = device.newTextureWithDescriptor(&descriptor).unwrap();
        let camera = Camera {
            kind: CameraKind::Persp,
            ..Camera::default()
        };
        layer.encode(gpu, &buffer, (&target, &picture), &camera, Rgb::new(0, 0, 255));
        buffer.commit();
        buffer.waitUntilCompleted();
        let start = std::time::Instant::now();
        assert!(!layer.shown(true, start));
        assert!(layer.shown(false, start), "the first flat frame");
        layer.sweep(start + crate::release::GRACE / 2);
        assert!(
            layer.picture.is_some() && layer.depth.is_some(),
            "kept for a quick way back"
        );
        layer.sweep(start + crate::release::GRACE);
        assert!(
            layer.picture.is_none() && layer.depth.is_none() && layer.mesh.is_none(),
            "gone once the view stayed flat for a while"
        );
        let mut pixels = vec![0u8; width * height * 4];
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width,
                height,
                depth: 1,
            },
        };
        // SAFETY: The buffer holds the region's rows of 4 bytes per pixel, and the GPU has finished with the texture.
        unsafe {
            target.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::from(pixels.as_mut_slice()).cast(),
                width * 4,
                region,
                0,
            );
        }
        let at = |x: usize, y: usize| {
            let i = (y * width + x) * 4;
            [pixels[i + 2], pixels[i + 1], pixels[i]]
        };
        assert_eq!(at(200, 100), [255, 0, 0], "the picture in the middle");
        assert_eq!(at(1, 1), [0, 0, 255], "the background in the corner");
    }

    #[test]
    fn the_affine_map_takes_the_picture_corners_to_the_screen_corners() {
        let m = super::mapping(
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            [[10.0, 20.0], [110.0, 20.0], [10.0, 70.0]],
        )
        .unwrap();
        assert_eq!((m.a, m.b, m.c, m.d, m.tx, m.ty), (100.0, 0.0, 0.0, 50.0, 10.0, 20.0));
    }

    fn camera(kind: CameraKind, rotation: [f32; 3]) -> Camera {
        Camera {
            kind,
            rotation,
            ..Camera::default()
        }
    }

    /// A red picture of 40 × 20 pixels laid on the surface of `camera` over blue, as red, green, blue and alpha.
    fn laid(camera: &Camera) -> Vec<[u8; 4]> {
        let (width, height) = (40, 20);
        let picture: Vec<u8> = [0u8, 0, 255, 255].repeat(width * height);
        let bounds = CGRect::new(CGPoint::ZERO, CGSize::new(40.0, 20.0));
        let drawn = crate::sprites::bitmap(width, height, 1.0, (0.0, 0.0), &|ctx| {
            draw_with_core_graphics(
                ctx,
                picture.clone(),
                (width, height),
                bounds,
                camera,
                Rgb::new(0, 0, 255),
            );
        })
        .unwrap();
        drawn
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[b, g, r, a]| [r, g, b, a])
            .collect()
    }

    fn red(p: [u8; 4]) -> bool {
        p[0] > 200 && p[2] < 60
    }

    fn blue(p: [u8; 4]) -> bool {
        p[2] > 200 && p[0] < 60
    }

    #[test]
    fn core_graphics_lays_the_picture_in_the_middle_with_the_background_around_it() {
        for kind in [CameraKind::Ortho, CameraKind::Persp, CameraKind::Flat] {
            let pixels = laid(&camera(kind, [0.0; 3]));
            let middle = pixels[10 * 40 + 20];
            // The perspective camera draws a 48 × 48 mesh, whose smoothed seams cover every pixel at this size.
            assert!(middle[0] > 150 && middle[0] > middle[2], "{kind:?}: {middle:?}");
            assert!(blue(pixels[0]), "{kind:?}: {:?}", pixels[0]);
        }
    }

    #[test]
    fn core_graphics_bends_the_picture_round_a_band() {
        let pixels = laid(&camera(CameraKind::Mobius, Camera::default().rotation));
        assert!(pixels.iter().any(|&p| red(p)), "the band shows the picture");
        assert!(pixels.iter().any(|&p| blue(p)), "and the background beside it");
    }

    #[test]
    fn three_corners_in_a_line_have_no_affine_map() {
        let line = [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]];
        assert!(super::mapping(line, [[0.0, 0.0], [5.0, 0.0], [0.0, 5.0]]).is_none());
        let m = super::mapping(
            [[0.5, 0.5], [1.0, 0.5], [0.5, 1.0]],
            [[0.0, 0.0], [0.0, 10.0], [-10.0, 0.0]],
        )
        .unwrap();
        assert_eq!((m.a, m.b, m.c, m.d), (0.0, 20.0, -20.0, 0.0), "turned a quarter");
        assert_eq!((m.tx, m.ty), (10.0, -10.0));
    }

    #[test]
    fn a_frame_in_3d_shows_its_cells_in_the_middle_and_its_background_around_them() {
        use ide_terminal::{Cell, CellFlags, Cursor, CursorShape, Damage, InputModes, Point, Snapshot};
        let fonts = crate::render::Fonts::new(13.0, 1.0);
        let theme = crate::palette::theme(true, false);
        let (green, red_ground) = (Rgb::new(0, 220, 0), Rgb::new(220, 0, 0));
        let cell = Cell {
            ch: ' ',
            zero_width: vec![],
            fg: theme.palette.foreground,
            bg: green,
            underline_color: None,
            flags: CellFlags::default(),
            hyperlink: None,
        };
        let screen = Snapshot {
            columns: 6,
            lines: 3,
            rows: vec![vec![cell; 6]; 3],
            cursor: Cursor {
                point: Point { line: 0, column: 0 },
                shape: CursorShape::Block,
                visible: false,
                blinking: false,
                wide: false,
            },
            selection: None,
            display_offset: 0,
            history: 0,
            damage: Damage::Full,
            background: red_ground,
            modes: InputModes::default(),
            images: Default::default(),
            glyphs: Default::default(),
            objects: Default::default(),
            camera: ide_terminal::snapshot::Viewpoint(camera(CameraKind::Ortho, [0.0; 3])),
        };
        let overlay = crate::render::Overlay {
            focused: false,
            cursor_on: false,
            hide_cursor: true,
            marked: "",
            ghost: None,
            tint: None,
            final_line: None,
            flash: false,
        };
        let m = fonts.metrics;
        let bounds = crate::render::rect(
            0.0,
            0.0,
            2.0 * crate::render::INSET_X + 6.0 * m.cell_width,
            2.0 * crate::render::INSET_Y + 3.0 * m.cell_height,
        );
        let width = crate::render::clamp_to(bounds.size.width, 4096);
        let height = crate::render::clamp_to(bounds.size.height, 4096);
        let pixels = crate::sprites::bitmap(width, height, 1.0, (0.0, 0.0), &|ctx| {
            draw_3d(ctx, (&fonts, &theme), &screen, &overlay, bounds);
        })
        .unwrap();
        let at = |x: usize, y: usize| {
            let i = (y * width + x) * 4;
            [pixels[i + 2], pixels[i + 1], pixels[i]]
        };
        let middle = at(width / 2, height / 2);
        assert!(middle[1] > 180 && middle[0] < 60, "a cell: {middle:?}");
        let corner = at(0, 0);
        assert!(corner[0] > 180 && corner[1] < 60, "the background: {corner:?}");
    }
}
