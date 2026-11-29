//! Sizes and CPU-side contents of the storage buffers that `cull.wgsl` and `shader.wgsl` bind (`upload_mesh` of
//! infinimesh): `verts` (position and normal as two vec4 per vertex), `quads`, `pbs` (patch bounds), `disp`
//! (displacement tile pool), `dmax`, `lists` (tile lists per level), `plist`, `ptable`. Pure, so the limit logic
//! is testable without a GPU; `gpu_batch.cc` role (a batch is vertex data plus its index data).

use crate::infinimesh::displacement::{max_tiles_for, tile_bytes};
use crate::infinimesh::patch::{PatchMesh, LIST_CAP, NL};
use glam::Vec3;
use std::ops::Range;

/// Displacement pool budget of infinimesh (1 GiB), further capped by the device limit.
pub const DISP_BUDGET: u64 = 1024 << 20;
/// Tile resolution of the displacement layer.
pub const DISP_RES: u32 = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// Patch ids are 26 bit in the tile lists and indices are u32 in the buffers.
    TooManyPatches(u64),
    /// A buffer would not fit the device's storage binding or buffer size limit.
    BufferTooLarge { name: &'static str, bytes: u64, max: u64 },
}

/// Byte sizes of the buffers, and the tile pool / list capacities derived from them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferPlan {
    pub verts: u64,
    pub quads: u64,
    pub pbs: u64,
    pub disp: u64,
    pub dmax: u64,
    pub lists: u64,
    pub plist: u64,
    pub ptable: u64,
    pub max_tiles: u32,
    pub list_cap: u32,
    pub patch_count: u32,
}

impl BufferPlan {
    /// Total bytes, as `MeshGpu::bytes`.
    pub fn total(&self) -> u64 {
        [self.verts, self.quads, self.pbs, self.disp, self.dmax, self.lists, self.plist, self.ptable].iter().fold(0u64, |a, &b| a.saturating_add(b))
    }
}

/// Plans the buffers for `vert_count` vertices and `patch_count` patches under the device limits
/// (`max_storage_buffer_binding_size`, `max_buffer_size`). Sizes are computed in u64 and never wrap.
pub fn plan(vert_count: u64, patch_count: u64, max_storage_binding: u64, max_buffer: u64) -> Result<BufferPlan, PlanError> {
    if patch_count > u32::MAX as u64 {
        return Err(PlanError::TooManyPatches(patch_count));
    }
    let pc = patch_count as u32;
    let maxb = max_storage_binding.min(max_buffer);
    let list_cap = pc.max(LIST_CAP);
    let tb = tile_bytes(DISP_RES);
    let max_tiles = max_tiles_for(DISP_BUDGET.min(maxb), tb, pc);
    let p = BufferPlan {
        verts: vert_count.saturating_mul(32).max(16),
        quads: patch_count.saturating_mul(16).max(16),
        pbs: patch_count.saturating_mul(32).max(16),
        disp: (max_tiles as u64).saturating_mul(tb),
        dmax: patch_count.saturating_mul(4).max(16),
        lists: (NL as u64).saturating_mul(list_cap as u64).saturating_mul(16),
        plist: patch_count.saturating_mul(4).max(16),
        ptable: patch_count.saturating_mul(4).max(16),
        max_tiles,
        list_cap,
        patch_count: pc,
    };
    for (name, bytes) in [("verts", p.verts), ("quads", p.quads), ("pbs", p.pbs), ("disp", p.disp), ("lists", p.lists)] {
        if bytes > maxb {
            return Err(PlanError::BufferTooLarge { name, bytes, max: maxb });
        }
    }
    Ok(p)
}

/// `verts` contents: position then normal per vertex, each padded to a vec4 (`vp_`/`vn_` read `verts[i * 2]` and `[i * 2 + 1]`).
pub fn vertex_data(pos: &[Vec3], nrm: &[Vec3]) -> Vec<[f32; 4]> {
    let mut v = Vec::with_capacity(pos.len().min(nrm.len()) * 2);
    for (p, n) in pos.iter().zip(nrm) {
        v.push([p.x, p.y, p.z, 0.0]);
        v.push([n.x, n.y, n.z, 0.0]);
    }
    v
}

pub fn plan_for(mesh: &PatchMesh, max_storage_binding: u64, max_buffer: u64) -> Result<BufferPlan, PlanError> {
    plan(mesh.pos.len() as u64, mesh.quads.len() as u64, max_storage_binding, max_buffer)
}

/// Splits `total_items` items of `item_bytes` into consecutive ranges of at most `max_bytes` each, for uploads through
/// `write_buffer` pieces. A zero item size, zero limit or an item larger than the limit gives no ranges.
pub fn chunk_ranges(total_items: u64, item_bytes: u64, max_bytes: u64) -> Vec<Range<u64>> {
    if item_bytes == 0 || item_bytes > max_bytes {
        return Vec::new();
    }
    let per = max_bytes / item_bytes;
    let mut out = Vec::new();
    let mut at = 0u64;
    while at < total_items {
        let end = at.saturating_add(per).min(total_items);
        out.push(at..end);
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: u64 = 1 << 31;

    fn cube() -> PatchMesh {
        let pos = vec![Vec3::ZERO; 8];
        let nrm = vec![Vec3::Z; 8];
        PatchMesh { pos, nrm, quads: vec![[0, 1, 2, 3]; 6] }
    }

    #[test]
    fn a_cube_has_small_aligned_buffers() {
        let m = cube();
        let p = plan_for(&m, BIG, BIG).unwrap();
        assert_eq!((p.verts, p.quads, p.pbs), (8 * 32, 6 * 16, 6 * 32));
        assert_eq!(p.list_cap, LIST_CAP);
        assert_eq!(p.lists, NL as u64 * LIST_CAP as u64 * 16);
        assert_eq!(p.max_tiles, 6, "one tile per patch");
        for b in [p.verts, p.quads, p.pbs, p.disp, p.dmax, p.lists, p.plist, p.ptable] {
            assert_eq!(b % 4, 0);
        }
        assert_eq!(p.verts % 16, 0);
        assert!(p.total() > p.lists);
    }

    #[test]
    fn a_million_patches_scale_linearly_and_grow_the_lists() {
        let p = plan(1_000_000, 1_000_000, BIG, BIG).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!((p.quads, p.dmax, p.ptable), (16_000_000, 4_000_000, 4_000_000));
        assert_eq!(p.list_cap, 1_000_000, "lists follow the patch count above the default capacity");
        assert_eq!(p.lists, 10 * 1_000_000 * 16);
        assert!(p.max_tiles as u64 * tile_bytes(DISP_RES) <= DISP_BUDGET);
    }

    #[test]
    fn counts_beyond_u32_and_oversized_buffers_are_rejected() {
        assert_eq!(plan(1, u32::MAX as u64 + 1, BIG, BIG), Err(PlanError::TooManyPatches(u32::MAX as u64 + 1)));
        assert!(plan(u64::MAX, 10, BIG, BIG).is_err(), "no wrap on huge vertex counts");
        match plan(10, 10, 32 << 20, 32 << 20) {
            Err(PlanError::BufferTooLarge { name, .. }) => assert_eq!(name, "lists"),
            other => panic!("{other:?}"),
        }
        match plan(10, 10_000_000, 128 << 20, 128 << 20) {
            Err(PlanError::BufferTooLarge { name, .. }) => assert_eq!(name, "quads", "the first buffer over the limit"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_disp_pool_is_capped_by_the_device_limit() {
        let small = plan(8, 100_000, 64 << 20, 64 << 20);
        match small {
            Ok(p) => assert!(p.disp <= 64 << 20),
            Err(e) => assert!(matches!(e, PlanError::BufferTooLarge { .. })),
        }
    }

    #[test]
    fn chunks_respect_the_limit_and_cover_everything_once() {
        let r = chunk_ranges(10, 32, 100);
        assert_eq!(r, vec![0..3, 3..6, 6..9, 9..10]);
        assert!(r.iter().all(|c| (c.end - c.start) * 32 <= 100));
        let big = chunk_ranges(1_000_000_007, 32, 1 << 30);
        assert_eq!(big.iter().map(|c| c.end - c.start).sum::<u64>(), 1_000_000_007);
        assert!(big.windows(2).all(|w| w[0].end == w[1].start));
        assert!(chunk_ranges(5, 0, 100).is_empty() && chunk_ranges(5, 64, 32).is_empty() && chunk_ranges(0, 4, 8).is_empty());
        assert_eq!(chunk_ranges(u64::MAX, 1, u64::MAX).len(), 1);
    }

    #[test]
    fn vertex_data_interleaves_position_and_normal() {
        let v = vertex_data(&[Vec3::new(1.0, 2.0, 3.0)], &[Vec3::new(0.0, 0.0, 1.0)]);
        assert_eq!(v, vec![[1.0, 2.0, 3.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        assert!(vertex_data(&[Vec3::ZERO; 3], &[Vec3::Z; 2]).len() == 4);
    }
}
