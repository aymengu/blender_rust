//! The render pass of Infinimesh Mode: the `vs` / `fs` pipeline of `shader.wgsl` and one `draw_indexed_indirect`
//! per tile level (`draw_command.cc` `DrawIndirect` role: the draw arguments live in a GPU buffer written by the
//! cull pass, the CPU only records the calls). Each level reads its `LevelU` from a dynamic uniform offset of
//! `level * 256` and binds its own grid index buffer (the records of `draw_args` have `first_index == 0`).
//! Layout, offsets and index data are plain functions so they are testable without a GPU.

use super::context::GpuContext;
use super::draw_args::{record_offset, LEVELS};
use wgpu::util::DeviceExt;

/// Byte stride of one `LevelU` in the dynamic-offset uniform buffer (the usual `min_uniform_buffer_offset_alignment`).
pub const LEVEL_STRIDE: u64 = 256;
/// Bytes of `struct LevelU` (`level, a, b, c`, four u32).
pub const LEVEL_U_BYTES: u64 = 16;
/// Group 0 bindings of `shader.wgsl` (+ `common.wgsl`): `u`, `verts`, `quads`, `disp`, `lists`, `ptable`.
pub const GROUP0_BINDINGS: [u32; 6] = [0, 1, 2, 3, 4, 5];
/// Group 1 holds only `lv` (binding 0, dynamic offset).
pub const GROUP1_BINDING: u32 = 0;

/// Dynamic offset of the `LevelU` of `level`.
pub fn level_offset(level: usize) -> u32 {
    (level as u64 * LEVEL_STRIDE) as u32
}

/// Whether `LEVEL_STRIDE` is a valid dynamic offset step on a device whose `min_uniform_buffer_offset_alignment` is `align`
/// (every offset is a multiple of the stride, so the stride must be a multiple of the alignment).
pub fn offsets_valid(align: u32) -> bool {
    align != 0 && LEVEL_STRIDE % align as u64 == 0
}

/// The whole level uniform buffer: for each level `LevelU { level, a: display, b: 0, c: 0 }` at `level * 256`.
pub fn level_uniform_bytes(display: u32) -> Vec<u8> {
    let mut out = vec![0u8; LEVELS * LEVEL_STRIDE as usize];
    for l in 0..LEVELS {
        let at = l * LEVEL_STRIDE as usize;
        let words = [l as u32, display, 0, 0];
        out[at..at + LEVEL_U_BYTES as usize].copy_from_slice(bytemuck::cast_slice(&words));
    }
    out
}

/// Triangle list of the `2^level` x `2^level` quad grid of one tile: vertex `j * (r + 1) + i` is the grid point `(i, j)`
/// (`vs_core` recovers it with `vi % (r + 1)` and `vi / (r + 1)`), counter-clockwise, `6 * 4^level` indices.
pub fn grid_indices(level: u32) -> Vec<u32> {
    let r = 1u32 << level;
    let s = r + 1;
    let mut v = Vec::with_capacity(6 * (r as usize) * (r as usize));
    for j in 0..r {
        for i in 0..r {
            let a = j * s + i;
            let (b, c) = (a + 1, a + s);
            v.extend_from_slice(&[a, b, c, b, c + 1, c]);
        }
    }
    v
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: wgpu::BufferSize::new(size) },
        count: None,
    }
}

/// Entries of group 0: the frame uniforms, then the five read-only storage buffers.
pub fn group0_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    GROUP0_BINDINGS
        .iter()
        .map(|&b| {
            let ty = if b == 0 { wgpu::BufferBindingType::Uniform } else { wgpu::BufferBindingType::Storage { read_only: true } };
            buffer_entry(b, ty, false, 0)
        })
        .collect()
}

pub struct DrawPass {
    pub layout0: wgpu::BindGroupLayout,
    pub layout1: wgpu::BindGroupLayout,
    pub pipeline: wgpu::RenderPipeline,
    /// One grid index buffer per level.
    pub indices: Vec<wgpu::Buffer>,
    /// `LEVELS * 256` bytes, bound with a dynamic offset.
    pub level_buffer: wgpu::Buffer,
    pub level_group: wgpu::BindGroup,
}

impl DrawPass {
    /// Pipeline from `shader.wgsl` (entry points `vs`, `fs`), depth-tested triangle lists, plus the per-level index data and
    /// the level uniform buffer. `None` when the device's uniform offset alignment does not divide the 256 byte stride.
    pub fn new(gpu: &GpuContext, color: wgpu::TextureFormat, depth: wgpu::TextureFormat) -> Option<DrawPass> {
        let d = &gpu.device;
        if !offsets_valid(d.limits().min_uniform_buffer_offset_alignment) {
            return None;
        }
        let layout0 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("bgl_draw0"), entries: &group0_entries() });
        let layout1 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl_draw1"),
            entries: &[buffer_entry(GROUP1_BINDING, wgpu::BufferBindingType::Uniform, true, LEVEL_U_BYTES)],
        });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("draw_pl"), bind_group_layouts: &[&layout0, &layout1], push_constant_ranges: &[] });
        let sm = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("render"), source: wgpu::ShaderSource::Wgsl(crate::infinimesh::shaders::with_common(crate::infinimesh::shaders::RENDER).into()) });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("draw_levels"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &sm, entry_point: "vs", compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: depth, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less, stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sm,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: color, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        let indices = (0..LEVELS as u32)
            .map(|l| d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("grid_indices"), contents: bytemuck::cast_slice(&grid_indices(l)), usage: wgpu::BufferUsages::INDEX }))
            .collect();
        let level_buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("level_u"), contents: &level_uniform_bytes(0), usage: wgpu::BufferUsages::UNIFORM });
        let level_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("level_bg"),
            layout: &layout1,
            entries: &[wgpu::BindGroupEntry { binding: GROUP1_BINDING, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &level_buffer, offset: 0, size: wgpu::BufferSize::new(LEVEL_U_BYTES) }) }],
        });
        Some(DrawPass { layout0, layout1, pipeline, indices, level_buffer, level_group })
    }

    /// Records the frame's draws: `group0` is the bind group of `layout0`, `args` the indirect buffer of `draw_args`.
    /// One `draw_indexed_indirect` per level, the level uniform selected by its dynamic offset.
    pub fn record<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>, group0: &'a wgpu::BindGroup, args: &'a wgpu::Buffer) {
        rp.set_pipeline(&self.pipeline);
        rp.set_bind_group(0, group0, &[]);
        for l in 0..LEVELS {
            rp.set_bind_group(1, &self.level_group, &[level_offset(l)]);
            rp.set_index_buffer(self.indices[l].slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed_indirect(args, record_offset(l));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::draw_args::index_count;
    use super::*;
    use naga::{front::wgsl, valid::{Capabilities, ValidationFlags, Validator}, ShaderStage};

    #[test]
    fn level_offsets_are_multiples_of_256() {
        for l in 0..LEVELS {
            assert_eq!(level_offset(l) % 256, 0);
            assert_eq!(level_offset(l) as usize, l * 256);
        }
        assert_eq!(level_uniform_bytes(0).len(), LEVELS * 256);
    }

    #[test]
    fn stride_fits_the_alignment_limits() {
        for a in [4, 16, 32, 64, 128, 256] {
            assert!(offsets_valid(a), "{a}");
        }
        assert!(!offsets_valid(0) && !offsets_valid(512) && !offsets_valid(192));
    }

    #[test]
    fn level_uniforms_hold_level_and_display_flag() {
        let b = level_uniform_bytes(1);
        let w: &[u32] = bytemuck::cast_slice(&b[3 * 256..3 * 256 + 16]);
        assert_eq!(w, &[3, 1, 0, 0]);
        assert!(b[16..256].iter().all(|&x| x == 0), "padding stays zero");
    }

    #[test]
    fn grid_indices_match_the_args_index_counts() {
        for l in 0..LEVELS as u32 {
            let g = grid_indices(l);
            assert_eq!(Some(g.len() as u32), index_count(l));
            let n = ((1u32 << l) + 1).pow(2);
            assert!(g.iter().all(|&i| i < n));
        }
    }

    #[test]
    fn grid_triangles_are_counter_clockwise_and_cover_the_tile() {
        let l = 2;
        let (r, s) = (1u32 << l, (1u32 << l) + 1);
        let p = |i: u32| ((i % s) as f32, (i / s) as f32);
        let mut area = 0.0;
        for t in grid_indices(l).chunks(3) {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            assert!(cross > 0.0, "{t:?}");
            area += cross / 2.0;
        }
        assert_eq!(area, (r * r) as f32);
    }

    /// The pipeline description checked against the shader: entry points, stages and every `@group/@binding`.
    #[test]
    fn pipeline_matches_the_render_shader() {
        let src = crate::infinimesh::shaders::with_common(crate::infinimesh::shaders::RENDER);
        let module = wgsl::parse_str(&src).expect("render shader parses");
        Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).expect("render shader validates");
        let stage = |n: &str| module.entry_points.iter().find(|e| e.name == n).map(|e| e.stage);
        assert_eq!(stage("vs"), Some(ShaderStage::Vertex));
        assert_eq!(stage("fs"), Some(ShaderStage::Fragment));
        let mut used: Vec<(u32, u32)> = module.global_variables.iter().filter_map(|(_, g)| g.binding.as_ref().map(|b| (b.group, b.binding))).collect();
        used.sort();
        let mut want: Vec<(u32, u32)> = GROUP0_BINDINGS.iter().map(|&b| (0, b)).collect();
        want.push((1, GROUP1_BINDING));
        assert_eq!(used, want);
        assert_eq!(group0_entries().len(), GROUP0_BINDINGS.len());
    }
}
