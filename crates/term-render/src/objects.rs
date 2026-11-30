//! The 3D objects of the Ratty Graphics Protocol (F223) over the terminal: each model fitted to its cells, turned,
//! animated and lit as Ratty does, drawn with Metal into a pass of its own with a depth buffer, or with Core Graphics
//! where there is no GPU, its triangles sorted far to near.

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGContext;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCompareFunction, MTLDepthStencilDescriptor, MTLDevice, MTLIndexType, MTLLibrary,
    MTLLoadAction, MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLResourceOptions, MTLScissorRect, MTLStorageMode, MTLStoreAction, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};
use term_session::Snapshot;
use term_session::model::Model;
use term_session::ratty::Drawn3d;

pub(crate) const SHADER: &str = include_str!("objects.metal");
/// How fast an animated object spins, in radians a second, and bobs, as Ratty's defaults.
const SPIN: f32 = 1.4;
const BOB_SPEED: f32 = 2.2;
const BOB: f32 = 0.08;
/// The light: from the upper right in front, and how much of it reaches every face anyway.
const LIGHT: [f32; 4] = [0.35, 0.55, 0.75, 0.35];

/// A vertex as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

/// What the shader takes for one mesh.
#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    transform: [f32; 16],
    rotation: [f32; 16],
    tint: [f32; 4],
    light: [f32; 4],
    viewport: [f32; 2],
    brightness: f32,
    textured: f32,
}

/// The matrix from a model's units to the drawable's pixels (y up, z towards the viewer), with its rotation alone
/// for the normals; `place` maps the core's cell pixels to the drawable's.
pub(crate) fn transform(object: &Drawn3d, place: impl Fn([f64; 4]) -> [f64; 4]) -> ([f32; 16], [f32; 16]) {
    let [x, y, w, h] = place(object.cells);
    let [_, _, screen_width, screen_height] = place([0.0, 0.0, object.screen[0], object.screen[1]]);
    let [_, _, _, cell_height] = place([0.0, 0.0, 0.0, object.cell_height]);
    let style = &object.style;
    let (spin, bob) = if style.animate {
        let t = object.seconds;
        (t * SPIN, (t * BOB_SPEED).sin() * BOB)
    } else {
        (0.0, 0.0)
    };
    #[expect(clippy::cast_possible_truncation, reason = "pixels of a drawable, far within f32")]
    let (cx, cy, scale) = (
        (x + w / 2.0 + f64::from(style.offset[0]) * screen_width) as f32,
        (-(y + h / 2.0) + f64::from(style.offset[1]) * screen_height + f64::from(bob) * cell_height) as f32,
        (w.max(h) * 0.9) as f32 * style.scale,
    );
    let oblique = if style.depth > 0.0 {
        multiply(rotate_y(0.75), rotate_x(0.35))
    } else {
        IDENTITY
    };
    let [rx, ry, rz] = style.rotation.map(f32::to_radians);
    let explicit = multiply(multiply(rotate_x(rx), rotate_y(ry)), rotate_z(rz));
    let animated = multiply(rotate_y(spin), rotate_x(spin * 0.7));
    let rotation = multiply(multiply(oblique, explicit), animated);
    let scaled = [
        style.scale3[0] * scale,
        style.scale3[1] * scale,
        style.scale3[2] * scale,
    ];
    let mut matrix = multiply(rotation, scale_by(scaled));
    matrix[12] = cx;
    matrix[13] = cy;
    matrix[14] = style.depth * 4.0 + style.offset[2];
    (matrix, rotation)
}

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// `a` after `b`, column-major.
fn multiply(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            out[column * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum();
        }
    }
    out
}

fn rotate_x(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [1.0, 0.0, 0.0, 0.0, 0.0, c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn rotate_y(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn rotate_z(a: f32) -> [f32; 16] {
    let (s, c) = a.sin_cos();
    [c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn scale_by([x, y, z]: [f32; 3]) -> [f32; 16] {
    [x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn apply(m: &[f32; 16], [x, y, z]: [f32; 3], w: f32) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r] * w)
}

/// A vertex's colour: the mesh's base, the vertex's own, the object's tint.
fn tinted(model_colour: [f32; 4], tint: [f32; 4]) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| model_colour[i] * tint[i])
}

fn tint_of(object: &Drawn3d) -> [f32; 4] {
    object.style.color.map_or([1.0; 4], |[r, g, b]| {
        [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0]
    })
}

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// A mesh on the GPU: its vertices, its indices and how many, its texture.
struct UploadedMesh {
    vertices: Buffer,
    indices: Buffer,
    count: usize,
    texture: Option<Texture>,
}

/// The buffers of a model's meshes on the GPU.
struct Uploaded {
    model: Arc<Model>,
    meshes: Vec<UploadedMesh>,
}

/// What a surface keeps for drawing objects while its frames show some: the depth buffer and the models' buffers.
#[derive(Default)]
pub(crate) struct ObjectLayer {
    depth: Option<Texture>,
    models: HashMap<u64, Uploaded>,
    unused: crate::release::Unused,
}

impl std::fmt::Debug for ObjectLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectLayer")
            .field("models", &self.models.len())
            .finish()
    }
}

impl ObjectLayer {
    /// Draws `screen`'s objects over `target` in a pass of their own, placed as `placing` says and clipped to its
    /// grid, all in drawable pixels.
    pub(crate) fn encode(
        &mut self,
        gpu: &crate::gpu::Gpu,
        buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        target: &ProtocolObject<dyn MTLTexture>,
        screen: &Snapshot,
        ((origin, cell, measured), grid): crate::images::Placing,
    ) {
        let device = gpu.device();
        let place = |[x, y, w, h]: [f64; 4]| {
            let (sx, sy) = (cell.0 / measured.0.max(1.0), cell.1 / measured.1.max(1.0));
            [origin.0 + x * sx, origin.1 + y * sy, w * sx, h * sy]
        };
        let objects = &screen.objects.0;
        self.models.retain(|key, known| {
            objects
                .iter()
                .any(|o| o.model.key == *key && Arc::ptr_eq(&o.model, &known.model))
        });
        if objects.is_empty() {
            return;
        }
        let Some((pipeline, depth_state)) = gpu.objects_pipeline() else {
            return;
        };
        let (width, height) = (target.width(), target.height());
        let Some(depth) = self.depth(device, width, height) else {
            return;
        };
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: Every render pass descriptor has colour attachment 0.
        let colour = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        colour.setTexture(Some(target));
        colour.setLoadAction(MTLLoadAction::Load);
        colour.setStoreAction(MTLStoreAction::Store);
        let attachment = pass.depthAttachment();
        attachment.setTexture(Some(&depth));
        attachment.setLoadAction(MTLLoadAction::Clear);
        attachment.setStoreAction(MTLStoreAction::DontCare);
        attachment.setClearDepth(1.0);
        for object in objects {
            self.upload(device, &object.model);
        }
        let Some(encoder) = crate::encoding::Encoding::begin(buffer, &pass) else {
            return;
        };
        encoder.setRenderPipelineState(pipeline);
        encoder.setDepthStencilState(Some(depth_state));
        let clamp = |v: f64, most: usize| crate::render::clamp_to(v.max(0.0), most);
        let (x, y) = (clamp(grid[0], width), clamp(grid[1], height));
        encoder.setScissorRect(MTLScissorRect {
            x,
            y,
            width: clamp(grid[2], width - x).max(1),
            height: clamp(grid[3], height - y).max(1),
        });
        #[expect(clippy::cast_precision_loss, reason = "a drawable's size")]
        let viewport = [width as f32, height as f32];
        for object in objects {
            let (matrix, rotation) = transform(object, place);
            let tint = tint_of(object);
            let Some(uploaded) = self.models.get(&object.model.key) else {
                continue;
            };
            for UploadedMesh {
                vertices,
                indices,
                count,
                texture,
            } in &uploaded.meshes
            {
                let uniforms = Uniforms {
                    transform: matrix,
                    rotation,
                    tint,
                    light: LIGHT,
                    viewport,
                    brightness: object.style.brightness,
                    textured: if texture.is_some() { 1.0 } else { 0.0 },
                };
                // SAFETY: Buffer 0 holds the mesh's vertices, the uniforms are copied by Metal before the call
                // returns, the texture is bound only where the mesh has one, and the indices are `count` u32s.
                unsafe {
                    encoder.setVertexBuffer_offset_atIndex(Some(vertices), 0, 0);
                    encoder.setVertexBytes_length_atIndex(NonNull::from(&uniforms).cast(), size_of::<Uniforms>(), 1);
                    encoder.setFragmentBytes_length_atIndex(NonNull::from(&uniforms).cast(), size_of::<Uniforms>(), 0);
                    encoder.setFragmentTexture_atIndex(texture.as_deref(), 0);
                    encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(
                        MTLPrimitiveType::Triangle,
                        *count,
                        MTLIndexType::UInt32,
                        indices,
                        0,
                    );
                }
            }
        }
    }

    /// A frame drawn at `now` showed objects or not; whether what the layer keeps for them waits to go.
    pub(crate) fn shown(&mut self, any: bool, now: std::time::Instant) -> bool {
        self.unused.frame(any, now) && (self.depth.is_some() || !self.models.is_empty())
    }

    /// Lets go of the depth buffer and the models once frames went without objects for a while.
    pub(crate) fn sweep(&mut self, now: std::time::Instant) {
        if self.unused.expired(now) {
            self.depth = None;
            self.models.clear();
        }
    }

    fn depth(&mut self, device: &ProtocolObject<dyn MTLDevice>, width: usize, height: usize) -> Option<Texture> {
        if let Some(depth) = self
            .depth
            .as_ref()
            .filter(|d| d.width() == width && d.height() == height)
        {
            return Some(depth.clone());
        }
        // SAFETY: A plain two-dimensional texture without mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::Depth32Float,
                width,
                height,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        descriptor.setStorageMode(MTLStorageMode::Private);
        self.depth = device.newTextureWithDescriptor(&descriptor);
        self.depth.clone()
    }

    fn upload(&mut self, device: &ProtocolObject<dyn MTLDevice>, model: &Arc<Model>) -> Option<&Uploaded> {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.models.entry(model.key) {
            let mut meshes = Vec::new();
            for mesh in &model.meshes {
                let vertices: Vec<Vertex> = (0..mesh.positions.len())
                    .map(|i| Vertex {
                        position: mesh.positions[i],
                        normal: mesh.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]),
                        uv: mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                        color: tinted(mesh.colors.get(i).copied().unwrap_or([1.0; 4]), mesh.base),
                    })
                    .collect();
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
                // SAFETY: `Vertex` is plain floats laid out as C does, so its bytes are what the shader reads.
                let vertex_bytes = unsafe {
                    std::slice::from_raw_parts(vertices.as_ptr().cast::<u8>(), size_of_val(vertices.as_slice()))
                };
                let index_bytes: Vec<u8> = mesh.indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
                let texture = mesh
                    .texture
                    .as_ref()
                    .and_then(|pixels| crate::images::upload(device, pixels));
                meshes.push(UploadedMesh {
                    vertices: buffer(vertex_bytes)?,
                    indices: buffer(&index_bytes)?,
                    count: mesh.indices.len(),
                    texture,
                });
            }
            slot.insert(Uploaded {
                model: Arc::clone(model),
                meshes,
            });
        }
        self.models.get(&model.key)
    }
}

/// The pipeline of the objects' pass on `device`; none where Metal refused it.
pub(crate) fn pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    archive: Option<&crate::archive::Archive>,
) -> Option<crate::gpu::DepthPipeline> {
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

/// Draws `screen`'s objects into `ctx`, a flipped context in points with cells of `m`, as flat-shaded triangles
/// from the farthest to the nearest, for pictures of the view and where there is no GPU.
pub(crate) fn draw_with_core_graphics(ctx: &CGContext, m: &crate::render::Metrics, screen: &Snapshot) {
    if screen.objects.0.is_empty() {
        return;
    }
    let ((origin, cell, measured), grid) = crate::images::placing(m, 1.0, screen);
    let place = |[x, y, w, h]: [f64; 4]| {
        let (sx, sy) = (cell.0 / measured.0.max(1.0), cell.1 / measured.1.max(1.0));
        [origin.0 + x * sx, origin.1 + y * sy, w * sx, h * sy]
    };
    let light = unit([LIGHT[0], LIGHT[1], LIGHT[2]]);
    let mut triangles: Vec<(f32, [[f64; 2]; 3], [f64; 4])> = Vec::new();
    for object in &screen.objects.0 {
        let (matrix, _) = transform(object, place);
        let tint = tint_of(object);
        for mesh in &object.model.meshes {
            let average = mesh.texture.as_ref().map_or([1.0; 4], |pixels| average(pixels));
            let points: Vec<[f32; 3]> = mesh.positions.iter().map(|p| apply(&matrix, *p, 1.0)).collect();
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|i| usize::try_from(triangle[i]).unwrap_or(0));
                let (Some(pa), Some(pb), Some(pc)) = (points.get(a), points.get(b), points.get(c)) else {
                    continue;
                };
                let normal = unit(cross(sub(*pb, *pa), sub(*pc, *pa)));
                let facing = (normal[0] * light[0] + normal[1] * light[1] + normal[2] * light[2]).abs();
                let lit = LIGHT[3] + (1.0 - LIGHT[3]) * facing;
                let corner = mesh.colors.get(a).copied().unwrap_or([1.0; 4]);
                let base = [0, 1, 2, 3].map(|i| corner[i] * mesh.base[i] * tint[i] * average[i]);
                let colour = [0, 1, 2].map(|i| f64::from((base[i] * lit * object.style.brightness).min(1.0)));
                let depth = (pa[2] + pb[2] + pc[2]) / 3.0;
                let flat = |p: &[f32; 3]| [f64::from(p[0]), -f64::from(p[1])];
                triangles.push((
                    depth,
                    [flat(pa), flat(pb), flat(pc)],
                    [colour[0], colour[1], colour[2], f64::from(base[3])],
                ));
            }
        }
    }
    triangles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let c = Some(ctx);
    CGContext::save_g_state(c);
    CGContext::clip_to_rect(
        c,
        CGRect::new(CGPoint::new(grid[0], grid[1]), CGSize::new(grid[2], grid[3])),
    );
    for (_, [p, q, r], [red, green, blue, alpha]) in triangles {
        CGContext::set_rgb_fill_color(c, red, green, blue, alpha);
        CGContext::begin_path(c);
        CGContext::move_to_point(c, p[0], p[1]);
        CGContext::add_line_to_point(c, q[0], q[1]);
        CGContext::add_line_to_point(c, r[0], r[1]);
        CGContext::close_path(c);
        CGContext::fill_path(c);
    }
    CGContext::restore_g_state(c);
}

/// The mean colour of a picture, for a texture where triangles are drawn flat.
fn average(pixels: &term_session::graphics::Pixels) -> [f32; 4] {
    let count = pixels.rgba.len() / 4;
    if count == 0 {
        return [1.0; 4];
    }
    let mut sum = [0u64; 4];
    for p in pixels.rgba.as_chunks::<4>().0 {
        for i in 0..4 {
            sum[i] += u64::from(p[i]);
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "a mean of bytes")]
    sum.map(|s| s as f32 / count as f32 / 255.0)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length > 0.0 {
        v.map(|c| c / length)
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use objc2_metal::{MTLOrigin, MTLRegion, MTLSize};

    use super::*;

    /// A screen of `columns` × `lines` empty cells on black.
    fn blank(columns: usize, lines: usize) -> Snapshot {
        use term_session::{Cell, CellFlags, Cursor, CursorShape, Damage, InputModes, Point, Rgb};
        let black = Rgb::new(0, 0, 0);
        let cell = Cell {
            ch: ' ',
            zero_width: vec![],
            fg: Rgb::new(255, 255, 255),
            bg: black,
            underline_color: None,
            flags: CellFlags::default(),
            hyperlink: None,
        };
        Snapshot {
            columns,
            lines,
            rows: vec![vec![cell; columns]; lines],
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
            background: black,
            modes: InputModes::default(),
            images: Default::default(),
            glyphs: Default::default(),
            objects: Default::default(),
            camera: Default::default(),
        }
    }

    const CUBE: &[u8] = b"v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\n";

    #[test]
    fn a_red_cube_fills_the_middle_of_its_cells_on_the_gpu_and_with_core_graphics() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let model = Arc::new(term_session::model::read(term_session::model::Format::Obj, CUBE, true, None, 1).unwrap());
        let fonts = crate::render::Fonts::new(13.0, 2.0);
        let m = fonts.metrics;
        let measured = (f64::from(m.pixels(m.cell_width)), f64::from(m.pixels(m.cell_height)));
        let mut screen = blank(8, 4);
        screen.objects = term_session::snapshot::Objects(vec![Drawn3d {
            model,
            cells: [2.0 * measured.0, measured.1, 4.0 * measured.0, 2.0 * measured.1],
            screen: [8.0 * measured.0, 4.0 * measured.1],
            cell_height: measured.1,
            style: term_session::ratty::Style {
                color: Some([255, 0, 0]),
                ..Default::default()
            },
            seconds: 0.0,
        }]);
        let (width, height) = (
            crate::render::clamp_to((2.0 * crate::render::INSET_X + 8.0 * m.cell_width) * 2.0, 4096),
            crate::render::clamp_to((2.0 * crate::render::INSET_Y + 4.0 * m.cell_height) * 2.0, 4096),
        );
        let device = gpu.device();
        if !device.hasUnifiedMemory() {
            return;
        }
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
        let buffer = gpu.command_buffer().unwrap();
        let mut layer = ObjectLayer::default();
        layer.encode(gpu, &buffer, &target, &screen, crate::images::placing(&m, 2.0, &screen));
        buffer.commit();
        buffer.waitUntilCompleted();
        let mut gpu_pixels = vec![0u8; width * height * 4];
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
                NonNull::from(gpu_pixels.as_mut_slice()).cast(),
                width * 4,
                region,
                0,
            );
        }
        let cpu_pixels = crate::sprites::bitmap(width, height, 2.0, (0.0, 0.0), &|ctx| {
            draw_with_core_graphics(ctx, &m, &screen)
        })
        .unwrap();
        let at = |pixels: &[u8], column: f64, line: f64| {
            let x = crate::render::clamp_to((crate::render::INSET_X + column * m.cell_width) * 2.0, width - 1);
            let y = crate::render::clamp_to((crate::render::INSET_Y + line * m.cell_height) * 2.0, height - 1);
            let i = (y * width + x) * 4;
            [pixels[i + 2], pixels[i + 1], pixels[i]]
        };
        for (pixels, by) in [(&gpu_pixels, "the GPU"), (&cpu_pixels, "Core Graphics")] {
            let middle = at(pixels, 4.0, 2.0);
            assert!(
                middle[0] > 80 && middle[1] < 40 && middle[2] < 40,
                "{by} shows {middle:?} in the middle, not red"
            );
            let away = at(pixels, 0.2, 3.8);
            assert_eq!(away, [0, 0, 0], "{by} draws nothing far from the cells");
        }
    }

    #[test]
    fn the_depth_buffer_and_models_go_once_frames_went_without_objects_for_a_while() {
        let Some(gpu) = crate::gpu::shared() else { return };
        let model = Arc::new(term_session::model::read(term_session::model::Format::Obj, CUBE, true, None, 1).unwrap());
        let m = crate::render::Fonts::new(13.0, 2.0).metrics;
        let mut screen = blank(4, 2);
        screen.objects = term_session::snapshot::Objects(vec![Drawn3d {
            model,
            cells: [0.0, 0.0, 20.0, 20.0],
            screen: [40.0, 40.0],
            cell_height: 20.0,
            style: term_session::ratty::Style::default(),
            seconds: 0.0,
        }]);
        // SAFETY: A plain two-dimensional texture without mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                64,
                64,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
        let target = gpu.device().newTextureWithDescriptor(&descriptor).unwrap();
        let buffer = gpu.command_buffer().unwrap();
        let mut layer = ObjectLayer::default();
        layer.encode(gpu, &buffer, &target, &screen, crate::images::placing(&m, 2.0, &screen));
        buffer.commit();
        let start = std::time::Instant::now();
        assert!(!layer.shown(true, start));
        assert!(layer.depth.is_some() && layer.models.len() == 1);
        assert!(layer.shown(false, start), "the first frame without objects");
        layer.sweep(start + crate::release::GRACE / 2);
        assert!(layer.depth.is_some(), "kept for a quick way back");
        layer.sweep(start + crate::release::GRACE);
        assert!(layer.depth.is_none() && layer.models.is_empty());
        buffer.waitUntilCompleted();
    }
}
