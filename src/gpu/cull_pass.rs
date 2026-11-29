//! The cull compute pass: bind group layout of `cull.wgsl` (group 0, bindings 0..=14), its `reset` and `cull`
//! pipelines and the dispatch size (`bgl_cull`, `cs_reset`, `cs_cull` and the `(pc + 63) / 64` dispatch of
//! infinimesh's `State`). The layout is plain data first so it can be checked against the shader without a GPU;
//! `draw_pass.hh` role: a pass owns its pipeline and bindings.

use super::context::GpuContext;

/// Threads per workgroup of the `cull` and `reset` entry points (`@workgroup_size(64)`).
pub const WORKGROUP: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Uniform,
    StorageRead,
    StorageReadWrite,
    /// Non-filterable float 2D texture (the Hi-Z pyramid).
    Texture,
}

/// (binding, kind) in `cull.wgsl` order.
pub const CULL_BINDINGS: [(u32, Kind); 15] = [
    (0, Kind::Uniform),          // u
    (1, Kind::StorageRead),      // verts
    (2, Kind::StorageRead),      // quads
    (3, Kind::StorageRead),      // pbs
    (4, Kind::StorageRead),      // dmax
    (5, Kind::StorageReadWrite), // lists
    (6, Kind::StorageReadWrite), // args
    (7, Kind::Texture),          // hiz
    (8, Kind::StorageRead),      // cbs
    (9, Kind::StorageRead),      // nodes_in
    (10, Kind::StorageReadWrite), // nodes_out
    (11, Kind::StorageReadWrite), // qctl
    (12, Kind::StorageReadWrite), // hz_rej
    (13, Kind::StorageReadWrite), // lists2
    (14, Kind::StorageReadWrite), // args2
];

/// Workgroups to dispatch for `patch_count` patches: `ceil(patch_count / 64)`, computed in u64 (no overflow near
/// `u32::MAX`), at least 1 so an empty mesh still runs `reset`-style bookkeeping safely.
pub fn dispatch_count(patch_count: u32) -> u32 {
    ((patch_count as u64 + WORKGROUP as u64 - 1) / WORKGROUP as u64).max(1) as u32
}

fn entry(binding: u32, kind: Kind) -> wgpu::BindGroupLayoutEntry {
    let ty = match kind {
        Kind::Uniform => wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        Kind::StorageRead => wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
        Kind::StorageReadWrite => wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None },
        Kind::Texture => wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
    };
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None }
}

pub fn layout_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    CULL_BINDINGS.iter().map(|&(b, k)| entry(b, k)).collect()
}

pub struct CullPass {
    pub layout: wgpu::BindGroupLayout,
    pub reset: wgpu::ComputePipeline,
    pub cull: wgpu::ComputePipeline,
}

impl CullPass {
    /// Builds the layout and the two pipelines; the shader is `common.wgsl` followed by `cull.wgsl`.
    pub fn new(gpu: &GpuContext) -> CullPass {
        let d = &gpu.device;
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("bgl_cull"), entries: &layout_entries() });
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cull_pl"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let sm = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("cull"), source: wgpu::ShaderSource::Wgsl(crate::infinimesh::shaders::with_common(crate::infinimesh::shaders::CULL).into()) });
        let mk = |label: &str, entry: &str| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(label), layout: Some(&pl), module: &sm, entry_point: entry, compilation_options: Default::default(), cache: None })
        };
        CullPass { reset: mk("cull_reset", "reset"), cull: mk("cull", "cull"), layout }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::{front::wgsl, AddressSpace, StorageAccess, TypeInner};

    /// (binding, kind) of every group 0 resource of the cull shader, as naga reads them.
    fn shader_bindings() -> Vec<(u32, Kind)> {
        let src = crate::infinimesh::shaders::with_common(crate::infinimesh::shaders::CULL);
        let m = wgsl::parse_str(&src).expect("cull parses");
        let mut out: Vec<(u32, Kind)> = m
            .global_variables
            .iter()
            .filter_map(|(_, g)| {
                let b = g.binding.as_ref()?;
                assert_eq!(b.group, 0);
                let kind = match g.space {
                    AddressSpace::Uniform => Kind::Uniform,
                    AddressSpace::Storage { access } if access.contains(StorageAccess::STORE) => Kind::StorageReadWrite,
                    AddressSpace::Storage { .. } => Kind::StorageRead,
                    AddressSpace::Handle => {
                        assert!(matches!(m.types[g.ty].inner, TypeInner::Image { .. }));
                        Kind::Texture
                    }
                    ref other => panic!("{other:?}"),
                };
                Some((b.binding, kind))
            })
            .collect();
        out.sort_by_key(|x| x.0);
        out
    }

    #[test]
    fn layout_entries_equal_the_bindings_of_cull_wgsl() {
        assert_eq!(shader_bindings(), CULL_BINDINGS.to_vec());
        let e = layout_entries();
        assert_eq!(e.len(), 15);
        assert!(e.windows(2).all(|w| w[0].binding < w[1].binding));
        assert!(e.iter().all(|x| x.visibility == wgpu::ShaderStages::COMPUTE));
    }

    #[test]
    fn dispatch_is_ceil_div_64_without_overflow() {
        assert_eq!(dispatch_count(0), 1);
        assert_eq!(dispatch_count(1), 1);
        assert_eq!(dispatch_count(64), 1);
        assert_eq!(dispatch_count(65), 2);
        assert_eq!(dispatch_count(240_000), 3750);
        assert_eq!(dispatch_count(u32::MAX), 67_108_864);
        assert!(crate::infinimesh::shaders::CULL.contains("@workgroup_size(64)"));
    }

    #[test]
    fn pipelines_build_when_a_gpu_exists_and_are_skipped_otherwise() {
        if let Some(gpu) = GpuContext::new_headless() {
            let _ = CullPass::new(&gpu);
        }
    }
}
