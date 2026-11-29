//! GPU solid pass: draws `SolidData` into an offscreen colour+depth target and reads it back as `0x00RRGGBB` pixels
//! for the softbuffer viewport region (`gpu_framebuffer.cc` readback role). Headless; `None` without a GPU.

use super::context::GpuContext;
use super::solid_mesh::{SolidData, SolidVertex};
use super::solid_shader::{SolidUniforms, SOURCE};
use super::target::{buffer_size, padded_bytes_per_row};
use wgpu::util::DeviceExt;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const IDS: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
/* The depth goes out as f32 bits through a colour target: not every device can copy a depth texture to a buffer,
   and R32Float is not renderable everywhere. */
const DEPTH_OUT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// What a frame gives back. `pixels` are top-down like the softbuffer; `ids` (object id + 1, 0 = none) and `depth`
/// (NDC z, 1 = far) are bottom-up like `workbench::SceneRender`, `width * height` each.
pub struct Frame {
    pub pixels: Vec<u32>,
    pub ids: Vec<u32>,
    pub depth: Vec<f32>,
}

/// Reverses the row order (GPU readbacks start at the top row, the CPU id and depth buffers at the bottom one).
pub fn flip_rows<T: Copy>(v: &[T], width: usize) -> Vec<T> {
    if width == 0 {
        return Vec::new();
    }
    v.chunks_exact(width).rev().flatten().copied().collect()
}

/// RGBA bytes to softbuffer pixels (`0x00RRGGBB`).
pub fn rgba_to_xrgb(rgba: &[u8]) -> Vec<u32> {
    rgba.chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect()
}

/// `unpad_rows` + per-pixel conversion (+ optional row flip) in one pass without intermediate vectors: the same result
/// as `rgba_to_xrgb(&unpad_rows(..))` (`flip` false) or `flip_rows(&convert(unpad_rows(..)), width)` (`flip` true).
pub fn read_pixels<T>(padded: &[u8], width: u32, height: u32, flip: bool, f: impl Fn([u8; 4]) -> T) -> Vec<T> {
    let (w, h, stride) = (width as usize, height as usize, padded_bytes_per_row(width) as usize);
    if w == 0 || h == 0 || padded.len() < stride * (h - 1) + w * 4 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let sy = if flip { h - 1 - y } else { y };
        out.extend(padded[sy * stride..sy * stride + w * 4].chunks_exact(4).map(|c| f([c[0], c[1], c[2], c[3]])));
    }
    out
}

/// Targets, readback buffers, uniform buffer and bind group for one size (`gpu_texture_pool.cc` role).
struct Targets {
    size: (u32, u32),
    color: wgpu::Texture,
    ids: wgpu::Texture,
    zout: wgpu::Texture,
    cv: wgpu::TextureView,
    dv: wgpu::TextureView,
    iv: wgpu::TextureView,
    zv: wgpu::TextureView,
    ubo: wgpu::Buffer,
    bind: wgpu::BindGroup,
    readback: wgpu::Buffer,
    id_rb: wgpu::Buffer,
    depth_rb: wgpu::Buffer,
}

/// Uploaded vertex/index buffers; `key` is the geometry signature they were built from (`None` for one-shot data).
struct Geom {
    key: Option<u64>,
    vbo: Option<wgpu::Buffer>,
    ibo: Option<wgpu::Buffer>,
    count: u32,
}

pub struct SolidPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    targets: std::cell::RefCell<Option<Targets>>,
    created: std::cell::Cell<u32>,
    geom: std::cell::RefCell<Option<Geom>>,
    uploads: std::cell::Cell<u32>,
}

impl SolidPass {
    pub fn new(gpu: &GpuContext) -> SolidPass {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("solid"), source: wgpu::ShaderSource::Wgsl(SOURCE.into()) });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("solid"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("solid"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solid"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<SolidVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: IDS, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: DEPTH_OUT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        SolidPass { pipeline, layout, targets: Default::default(), created: Default::default(), geom: Default::default(), uploads: Default::default() }
    }

    /// How many times the targets were (re)created.
    pub fn targets_created(&self) -> u32 {
        self.created.get()
    }

    /// How many times geometry was uploaded.
    pub fn geometry_uploads(&self) -> u32 {
        self.uploads.get()
    }

    fn upload(&self, gpu: &GpuContext, data: &SolidData, key: Option<u64>) -> Geom {
        let d = &gpu.device;
        self.uploads.set(self.uploads.get() + 1);
        let vbo = (!data.vertices.is_empty()).then(|| d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&data.vertices), usage: wgpu::BufferUsages::VERTEX }));
        let ibo = (!data.indices.is_empty()).then(|| d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&data.indices), usage: wgpu::BufferUsages::INDEX }));
        Geom { key, vbo, ibo, count: data.indices.len() as u32 }
    }

    fn make_targets(&self, gpu: &GpuContext, u: &SolidUniforms, width: u32, height: u32) -> Targets {
        let d = &gpu.device;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let tex = |format, usage| d.create_texture(&wgpu::TextureDescriptor { label: None, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] });
        let color = tex(COLOR, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = tex(DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let zout = tex(DEPTH_OUT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let ids = tex(IDS, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let (cv, dv, iv, zv) = (color.create_view(&Default::default()), depth.create_view(&Default::default()), ids.create_view(&Default::default()), zout.create_view(&Default::default()));
        let ubo = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(u), usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() }] });
        let rb = || d.create_buffer(&wgpu::BufferDescriptor { label: None, size: buffer_size(width, height), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let (readback, id_rb, depth_rb) = (rb(), rb(), rb());
        self.created.set(self.created.get() + 1);
        Targets { size: (width, height), color, ids, zout, cv, dv, iv, zv, ubo, bind, readback, id_rb, depth_rb }
    }

    /// Draws `data` at `width` x `height` over `background` (RGB) and returns the `width * height` pixels.
    pub fn render(&self, gpu: &GpuContext, data: &SolidData, u: &SolidUniforms, width: u32, height: u32, background: [f64; 3]) -> Option<Vec<u32>> {
        self.render_frame(gpu, data, u, width, height, background).map(|f| f.pixels)
    }

    /// `render` with the object ids and the depth.
    pub fn render_frame(&self, gpu: &GpuContext, data: &SolidData, u: &SolidUniforms, width: u32, height: u32, background: [f64; 3]) -> Option<Frame> {
        self.draw(gpu, &self.upload(gpu, data, None), u, width, height, background)
    }

    /// `render_frame` that keeps the uploaded buffers while `key` (the geometry signature) is unchanged: `build` only
    /// runs, and the data is only uploaded, when it differs from the last call (camera-only navigation skips both).
    pub fn render_cached(&self, gpu: &GpuContext, key: u64, build: impl FnOnce() -> SolidData, u: &SolidUniforms, width: u32, height: u32, background: [f64; 3]) -> Option<Frame> {
        {
            let mut g = self.geom.borrow_mut();
            if g.as_ref().map(|x| x.key) != Some(Some(key)) {
                *g = Some(self.upload(gpu, &build(), Some(key)));
            }
        }
        let g = self.geom.borrow();
        self.draw(gpu, g.as_ref()?, u, width, height, background)
    }

    fn draw(&self, gpu: &GpuContext, g: &Geom, u: &SolidUniforms, width: u32, height: u32, background: [f64; 3]) -> Option<Frame> {
        if width == 0 || height == 0 {
            return None;
        }
        let d = &gpu.device;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        {
            let mut slot = self.targets.borrow_mut();
            if slot.as_ref().map(|t| t.size) != Some((width, height)) {
                *slot = Some(self.make_targets(gpu, u, width, height));
            } else if let Some(t) = slot.as_ref() {
                gpu.queue.write_buffer(&t.ubo, 0, bytemuck::bytes_of(u));
            }
        }
        let slot = self.targets.borrow();
        let t = slot.as_ref()?;
        let (color, ids, zout, cv, dv, iv, zv, bind, readback, id_rb, depth_rb) = (&t.color, &t.ids, &t.zout, &t.cv, &t.dv, &t.iv, &t.zv, &t.bind, &t.readback, &t.id_rb, &t.depth_rb);
        let (vbo, ibo) = (&g.vbo, &g.ibo);
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("solid"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: cv, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: background[0], g: background[1], b: background[2], a: 1.0 }), store: wgpu::StoreOp::Store } }), Some(wgpu::RenderPassColorAttachment { view: iv, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }), Some(wgpu::RenderPassColorAttachment { view: zv, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 1.0f32.to_bits() as f64, g: 0.0, b: 0.0, a: 0.0 }), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: dv, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let (Some(v), Some(i)) = (&vbo, &ibo) {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, v.slice(..));
                pass.set_index_buffer(i.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..g.count, 0, 0..1);
            }
        }
        let layout = wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(padded_bytes_per_row(width)), rows_per_image: Some(height) };
        for (tx, aspect, buf) in [(color, wgpu::TextureAspect::All, readback), (ids, wgpu::TextureAspect::All, id_rb), (zout, wgpu::TextureAspect::All, depth_rb)] {
            enc.copy_texture_to_buffer(
                wgpu::ImageCopyTexture { texture: tx, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect },
                wgpu::ImageCopyBuffer { buffer: buf, layout },
                size,
            );
        }
        gpu.queue.submit([enc.finish()]);
        let receivers: Vec<_> = [readback, id_rb, depth_rb]
            .into_iter()
            .map(|b| {
                let (tx, rx) = std::sync::mpsc::channel();
                b.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    let _ = tx.send(r);
                });
                rx
            })
            .collect();
        d.poll(wgpu::Maintain::Wait);
        if !receivers.iter().all(|rx| matches!(rx.recv(), Ok(Ok(())))) {
            drop(slot);
            *self.targets.borrow_mut() = None;
            return None;
        }
        let pixels = read_pixels(&readback.slice(..).get_mapped_range(), width, height, false, |p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
        let ids = read_pixels(&id_rb.slice(..).get_mapped_range(), width, height, true, u32::from_le_bytes);
        let depth = read_pixels(&depth_rb.slice(..).get_mapped_range(), width, height, true, f32::from_le_bytes);
        readback.unmap();
        id_rb.unmap();
        depth_rb.unmap();
        Some(Frame { pixels, ids, depth })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::solid_mesh::build;
    use crate::mesh::Mesh;
    use glam::{Mat4, Vec3};

    #[test]
    fn rows_flip_bottom_up() {
        assert_eq!(flip_rows(&[1, 2, 3, 4, 5, 6], 2), vec![5, 6, 3, 4, 1, 2]);
        assert!(flip_rows::<u8>(&[1], 0).is_empty());
    }

    #[test]
    fn rgba_converts_to_xrgb() {
        assert_eq!(rgba_to_xrgb(&[1, 2, 3, 255, 255, 0, 0, 0]), vec![0x010203, 0xFF0000]);
        assert!(rgba_to_xrgb(&[1, 2, 3]).is_empty());
    }

    #[test]
    fn fused_readback_equals_the_old_chain() {
        let (w, h) = (3u32, 2u32);
        let stride = padded_bytes_per_row(w) as usize;
        let mut padded = vec![0u8; stride * h as usize];
        for y in 0..h as usize {
            for i in 0..(w as usize * 4) {
                padded[y * stride + i] = (y * 50 + i) as u8;
            }
        }
        let tight: Vec<u8> = (0..h as usize).flat_map(|y| padded[y * stride..y * stride + w as usize * 4].iter().copied()).collect();
        assert_eq!(read_pixels(&padded, w, h, false, |p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32), rgba_to_xrgb(&tight));
        let words: Vec<u32> = tight.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert_eq!(read_pixels(&padded, w, h, true, u32::from_le_bytes), flip_rows(&words, w as usize));
        assert!(read_pixels(&padded, 0, h, true, u32::from_le_bytes).is_empty());
        assert!(read_pixels(&padded[..4], w, h, false, u32::from_le_bytes).is_empty());
    }

    #[test]
    fn a_cube_covers_the_centre_when_a_gpu_exists() {
        let Some(gpu) = GpuContext::new_headless() else { return };
        let pass = SolidPass::new(&gpu);
        let vp = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(Vec3::new(3.0, 3.0, 3.0), Vec3::ZERO, Vec3::Z);
        let u = SolidUniforms { view_proj: vp.to_cols_array_2d(), light_dir: [0.3, 0.4, 0.9, 0.0], color: [0.8, 0.8, 0.8, 1.0] };
        let px = pass.render(&gpu, &build(&Mesh::cube(2.0)), &u, 64, 64, [0.0, 0.0, 0.0]).expect("render");
        assert_eq!(px.len(), 64 * 64);
        assert_ne!(px[32 * 64 + 32], 0, "cube in the centre");
        assert_eq!(px[0], 0, "background corner");
        let f = pass.render_frame(&gpu, &build(&Mesh::cube(2.0)), &u, 64, 64, [0.0, 0.0, 0.0]).expect("frame");
        assert_eq!((f.ids.len(), f.depth.len()), (64 * 64, 64 * 64));
        assert_eq!((f.ids[32 * 64 + 32], f.ids[0]), (0, 0), "build() carries id 0");
        assert!(f.depth[32 * 64 + 32] < 1.0 && f.depth[0] == 1.0);
    }
}
