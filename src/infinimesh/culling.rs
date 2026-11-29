//! GPU culling support: indirect-draw list entry packing, node-queue encoding, Hi-Z occlusion maths, frustum planes
//! and index generation. The compute shader itself is `shaders/cull.wgsl`; the encodings here must stay in sync with it.
//!
//! Migrated from Infinimesh `src/main.rs`; formulas and bit layouts unchanged.

use glam::{Mat4, Vec4};
#[cfg(test)]
use glam::Vec3;

use super::patch::*;

/// One quadtree node of the cull traversal: depth and 64-bit integer tile coordinates.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CullNode {
    d: u32,
    tx: u64,
    ty: u64,
}

/// Packs a node exactly like the DFS stack entries in cull.wgsl: (d, txl, tyl, txh | tyh << 16), high halves are 16 bits.
#[allow(dead_code)]
pub fn pack_node(n: &CullNode) -> [u32; 4] {
    [n.d, n.tx as u32, n.ty as u32, (((n.tx >> 32) & 0xFFFF) as u32) | ((((n.ty >> 32) & 0xFFFF) as u32) << 16)]
}

#[allow(dead_code)]
pub fn unpack_node(w: [u32; 4]) -> CullNode {
    CullNode { d: w[0], tx: (w[1] as u64) | (((w[3] & 0xFFFF) as u64) << 32), ty: (w[2] as u64) | (((w[3] >> 16) as u64) << 32) }
}

/// The four children of a packed node with the same u32 shift/or steps cull.wgsl uses (order: (0,0), (1,0), (0,1), (1,1)).
#[allow(dead_code)]
pub fn node_children_packed(w: [u32; 4]) -> [[u32; 4]; 4] {
    let (txl, tyl, txh, tyh) = (w[1], w[2], w[3] & 0xFFFF, w[3] >> 16);
    let (cxl, cyl) = (txl << 1, tyl << 1);
    let ch = ((txh << 1) | (txl >> 31)) | (((tyh << 1) | (tyl >> 31)) << 16);
    let cd = w[0] + 1;
    [[cd, cxl, cyl, ch], [cd, cxl + 1, cyl, ch], [cd, cxl, cyl + 1, ch], [cd, cxl + 1, cyl + 1, ch]]
}

/// Capacity (in nodes) of one node-queue buffer: 4 children per patch, scaled up slowly with the number of rounds, clamped to [1024, 2^24].
/// Overflow is not an error: the shader emits the node as a tile instead (see docs/DECISIONS.md, cull node work queue).
#[allow(dead_code)]
pub fn node_queue_capacity(patch_count: u32, rounds: u32) -> u32 {
    (patch_count as u64 * 4 * (1 + rounds as u64 / 8)).clamp(1024, 1 << 24) as u32
}

/// Number of expand rounds per frame: one per quadtree depth the shader can split to, `lmax - TILE_LEVEL + 1`.
pub fn queue_rounds(lmax: usize) -> u32 {
    (lmax.min(SHADER_MAX_LEVEL).saturating_sub(TILE_LEVEL) + 1) as u32
}

pub const QUEUE_ROUNDS_MAX: u32 = (SHADER_MAX_LEVEL - TILE_LEVEL + 1) as u32;

/// Hi-Z mip for a screen rect of `w_px` x `h_px` pixels, as in the Hi-Z block of cull.wgsl (`ceil(log2(max side))`, clamped).
#[allow(dead_code)]
pub fn hiz_mip_for_rect(w_px: f32, h_px: f32, mips: u32) -> u32 {
    let m = w_px.max(h_px).max(1.0).log2().ceil() as i32;
    m.clamp(0, mips as i32 - 1).max(0) as u32
}

/// Hi-Z occlusion test of a bounding sphere (reverse-Z): `near / (dist - r)` is its nearest depth, `hz` the minimum stored depth over its rect.
#[allow(dead_code)]
pub fn hiz_occluded(near: f32, dist: f32, r: f32, hz: f32) -> bool {
    near / (dist - r) * 1.02 < hz
}

/// CPU mirror of the `lists` entry packed in cull.wgsl and decoded in shader.wgsl (see docs/ARCHITECTURE.md).
/// Tile coordinates are 64-bit integers split into low/high u32; the high parts hold at most 8 bits here.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListEntry {
    pid: u32,
    edges: [u32; 4],
    depth: u32,
    tx: u64,
    ty: u64,
}

#[allow(dead_code)]
pub fn pack_list_entry(e: &ListEntry) -> [u32; 4] {
    let (txl, txh) = (e.tx as u32, (e.tx >> 32) as u32);
    let (tyl, tyh) = (e.ty as u32, (e.ty >> 32) as u32);
    let x = e.pid | (((txh >> 5) | ((tyh >> 5) << 3)) << 26);
    let y = e.edges[0]
        | (e.edges[1] << 4)
        | (e.edges[2] << 8)
        | (e.edges[3] << 12)
        | (e.depth << 16)
        | ((txh & 31) << 22)
        | ((tyh & 31) << 27);
    [x, y, txl, tyl]
}

#[allow(dead_code)]
pub fn unpack_list_entry(v: [u32; 4]) -> ListEntry {
    let xh = v[0] >> 26;
    let txh = ((v[1] >> 22) & 31) | ((xh & 7) << 5);
    let tyh = (v[1] >> 27) | ((xh >> 3) << 5);
    ListEntry {
        pid: v[0] & 0x3FF_FFFF,
        edges: [v[1] & 15, (v[1] >> 4) & 15, (v[1] >> 8) & 15, (v[1] >> 12) & 15],
        depth: (v[1] >> 16) & 63,
        tx: v[2] as u64 | ((txh as u64) << 32),
        ty: v[3] as u64 | ((tyh as u64) << 32),
    }
}

pub fn frustum_planes(m: &Mat4) -> [Vec4; 5] {
    let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
    let mut p = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 - r2];
    for pl in p.iter_mut() {
        let l = pl.truncate().length();
        *pl /= l;
    }
    p
}

pub fn build_indices(r: u32) -> Vec<u32> {
    let s = r + 1;
    let mut v = Vec::with_capacity((r * r * 6) as usize);
    for j in 0..r {
        for i in 0..r {
            let a = j * s + i;
            let b = a + 1;
            let c = a + s;
            let d = c + 1;
            v.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    v
}

/// Two-phase Hi-Z buffer sizes in bytes: (lists2, hz_rej). Disabled gives 16-byte placeholders that keep the bind group valid
/// (the shader bounds-checks every write); enabled mirrors `lists` (levels x list_cap x 16) and one u32 per patch.
pub fn phase2_sizes(patch_count: u32, list_cap: u32, enabled: bool) -> (u64, u64) {
    if !enabled {
        return (16, 16);
    }
    ((NL as u64 * list_cap as u64 * 16).max(16), (patch_count as u64 * 4).max(16))
}

#[cfg(test)]
mod list_pack_tests {
    use super::*;

    #[test]
    fn round_trip_all_depths() {
        for depth in 0..=SHADER_MAX_LEVEL as u32 {
            let top = (1u64 << depth) - 1;
            for &pid in &[0u32, 1, 0x3FF_FFFF, 123_456] {
                for &(tx, ty) in &[(0, 0), (top, 0), (0, top), (top, top), (top / 3, top / 5)] {
                    let e = ListEntry { pid, edges: [0, 5, 10, 15], depth, tx, ty };
                    assert_eq!(unpack_list_entry(pack_list_entry(&e)), e, "depth {depth}");
                }
            }
        }
    }

    #[test]
    fn high_parts_round_trip() {
        let e = ListEntry { pid: 7, edges: [15; 4], depth: 40, tx: (255u64 << 32) | 0xFFFF_FFFF, ty: (170u64 << 32) | 12345 };
        assert_eq!(unpack_list_entry(pack_list_entry(&e)), e);
    }

    #[test]
    fn f32_tile_coordinates_exact_up_to_max_level() {
        let top = (1u64 << SHADER_MAX_LEVEL) - 1;
        assert_eq!(top as f32 as u64, top, "2^24-1 must be exact in f32");
        assert_eq!(((top + 1) as f32) as u64, top + 1);
    }

    #[test]
    fn wgsl_sources_keep_the_documented_shifts() {
        let cull = include_str!("shaders/cull.wgsl");
        let rend = include_str!("shaders/shader.wgsl");
        for t in ["<< 26u", "(d << 16u)", "<< 22u", "<< 27u", "(e1 << 4u)", "(e3 << 12u)"] {
            assert!(cull.contains(t), "cull.wgsl lost `{t}`");
        }
        for t in [">> 26u", ">> 16u) & 63u", ">> 22u) & 31u", ">> 27u", "0x3FFFFFFu"] {
            assert!(rend.contains(t), "shader.wgsl lost `{t}`");
        }
    }
}

#[cfg(test)]
mod node_queue_tests {
    use super::*;

    #[test]
    fn node_pack_roundtrip() {
        for depth in 0..=SHADER_MAX_LEVEL as u32 {
            let top = (1u64 << depth) - 1;
            for &(tx, ty) in &[(0, 0), (top, 0), (0, top), (top, top), (top / 3, top / 5)] {
                let n = CullNode { d: depth, tx, ty };
                assert_eq!(unpack_node(pack_node(&n)), n, "depth {depth}");
            }
        }
        let n = CullNode { d: 40, tx: (0xFFFFu64 << 32) | 0xFFFF_FFFF, ty: (0x1234u64 << 32) | 99 };
        assert_eq!(unpack_node(pack_node(&n)), n);
    }

    #[test]
    fn node_children_match_reference() {
        for depth in 0..SHADER_MAX_LEVEL as u32 {
            let top = (1u64 << depth) - 1;
            for &(tx, ty) in &[(0, 0), (top, 0), (0, top), (top, top), (top / 3, top / 5)] {
                let n = CullNode { d: depth, tx, ty };
                let kids = node_children_packed(pack_node(&n));
                for (i, k) in kids.iter().enumerate() {
                    let want = CullNode { d: depth + 1, tx: tx * 2 + (i as u64 & 1), ty: ty * 2 + (i as u64 >> 1) };
                    assert_eq!(unpack_node(*k), want, "depth {depth} child {i}");
                }
            }
        }
    }

    #[test]
    fn node_queue_capacity_monotonic() {
        let mut last = 0;
        for pc in [0u32, 1, 100, 10_000, 240_000, 5_000_000, u32::MAX] {
            let c = node_queue_capacity(pc, 10);
            assert!(c >= last && (1024..=1 << 24).contains(&c));
            last = c;
        }
        let mut last = 0;
        for r in 0..=40 {
            let c = node_queue_capacity(240_000, r);
            assert!(c >= last);
            last = c;
        }
    }

    #[test]
    fn wgsl_stack_push_keeps_the_documented_shifts() {
        let cull = include_str!("shaders/cull.wgsl");
        for t in ["txl << 1u", "(txh << 1u) | (txl >> 31u)", "cxh | (cyh << 16u)", "node.w & 0xFFFFu", "node.w >> 16u"] {
            assert!(cull.contains(t), "cull.wgsl lost `{t}`");
        }
    }
}

#[cfg(test)]
mod hiz_model_tests {
    use super::*;

    #[test]
    fn hiz_mip_monotonic() {
        let mut last = 0;
        for w in [0.0f32, 0.5, 1.0, 2.0, 3.0, 8.0, 100.0, 5000.0] {
            let m = hiz_mip_for_rect(w, 1.0, 8);
            assert!(m >= last && m < 8, "w {w}");
            last = m;
        }
        assert_eq!(hiz_mip_for_rect(1.0, 1.0, 8), 0);
        assert_eq!(hiz_mip_for_rect(8.0, 3.0, 8), 3);
        assert_eq!(hiz_mip_for_rect(1e9, 1e9, 5), 4);
        assert_eq!(hiz_mip_for_rect(100.0, 100.0, 1), 0);
    }

    #[test]
    fn hiz_occluded_cases() {
        // reverse-Z: larger value = nearer. Occluder stored at 0.5 means anything with nearest depth < 0.5/1.02 is hidden.
        assert!(hiz_occluded(0.1, 10.0, 1.0, 0.5), "far sphere behind a near occluder");
        assert!(!hiz_occluded(0.1, 0.5, 0.1, 0.2), "sphere nearer (0.25) than the stored 0.2 is visible");
        let near = 0.1;
        let r = 1.0;
        let dist = 10.0;
        let dn = near / (dist - r);
        assert!(!hiz_occluded(near, dist, r, dn), "equal depth is visible");
        assert!(!hiz_occluded(near, dist, r, dn * 1.01), "inside the 2% slack stays visible");
        assert!(hiz_occluded(near, dist, r, dn * 1.03), "beyond the slack is occluded");
    }

    #[test]
    fn wgsl_hiz_block_keeps_the_modelled_math() {
        let cull = include_str!("shaders/cull.wgsl");
        for t in ["ceil(log2(max(max(wpx, hpx), 1.0)))", "clamp(mip, 0, i32(u.cfg2.y) - 1)", "let dn = near / (dist - r);", "dn * 1.02 < hz"] {
            assert!(cull.contains(t), "cull.wgsl lost `{t}`");
        }
    }
}

/// CPU model of the cull quadtree traversal: the per-thread DFS with a bounded stack (today's cull.wgsl) against the
/// level-by-level node queue (docs/DECISIONS.md). `want_split` stands in for the `edge_n`/`lod` decision.
#[cfg(test)]
mod cull_model_tests {
    use super::*;

    type Tile = (u32, u32, u64, u64); // (pid, depth, tx, ty)

    fn kids(n: &CullNode) -> [CullNode; 4] {
        let c = node_children_packed(pack_node(n));
        [unpack_node(c[0]), unpack_node(c[1]), unpack_node(c[2]), unpack_node(c[3])]
    }

    fn tile(pid: u32, n: &CullNode) -> Tile {
        (pid, n.d, n.tx, n.ty)
    }

    /// DFS exactly like the shader loop: split only if 4 children fit on the stack, otherwise emit the node.
    fn dfs(pids: &[u32], split: &dyn Fn(u32, &CullNode) -> bool, stack_cap: usize) -> Vec<Tile> {
        let mut out = Vec::new();
        for &pid in pids {
            let mut stack = vec![CullNode { d: 0, tx: 0, ty: 0 }];
            while let Some(n) = stack.pop() {
                if split(pid, &n) && stack.len() + 4 <= stack_cap {
                    stack.extend(kids(&n));
                } else {
                    out.push(tile(pid, &n));
                }
            }
        }
        out.sort();
        out
    }

    /// Round-based expansion: one round per depth, nodes that do not fit in the next buffer are emitted, leftovers after the last round too.
    fn queue(pids: &[u32], split: &dyn Fn(u32, &CullNode) -> bool, cap: usize, rounds: u32) -> Vec<Tile> {
        let mut out = Vec::new();
        let mut cur: Vec<(u32, CullNode)> = pids.iter().map(|&p| (p, CullNode { d: 0, tx: 0, ty: 0 })).collect();
        for _ in 0..rounds {
            let mut next = Vec::new();
            for (pid, n) in cur {
                if split(pid, &n) && next.len() + 4 <= cap {
                    next.extend(kids(&n).map(|k| (pid, k)));
                } else {
                    out.push(tile(pid, &n));
                }
            }
            cur = next;
        }
        out.extend(cur.iter().map(|(p, n)| tile(*p, n)));
        out.sort();
        out
    }

    /// Area of all tiles in units of the deepest tile; equals 4^maxd per root when the tiles partition the patch.
    fn covered(tiles: &[Tile], pids: usize, maxd: u32) -> u128 {
        assert!(!tiles.is_empty() && pids > 0);
        tiles.iter().map(|t| 4u128.pow(maxd - t.1)).sum::<u128>() / pids as u128
    }

    fn hash_split(pid: u32, n: &CullNode) -> bool {
        let h = (pid as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ n.tx.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ n.ty.wrapping_mul(0x1656_67B1_9E37_79F9) ^ n.d as u64;
        n.d < 8 && (n.d < 2 || (h >> 7) % 3 != 0)
    }

    /// LOD-like oracle: refine near a focus point, coarser away from it.
    fn focus_split(_pid: u32, n: &CullNode) -> bool {
        let k = (1u64 << n.d) as f64;
        let (cx, cy) = ((n.tx as f64 + 0.5) / k, (n.ty as f64 + 0.5) / k);
        let dist = (cx - 0.3).abs().max((cy - 0.7).abs());
        n.d < 12 && dist < 2.5 / k
    }

    #[test]
    fn dfs_equals_queue_tiles() {
        let pids = [0u32, 7, 123_456];
        let oracles: [&dyn Fn(u32, &CullNode) -> bool; 2] = [&hash_split, &focus_split];
        for split in oracles {
            let a = dfs(&pids, split, 128);
            let b = queue(&pids, split, usize::MAX, 25);
            assert_eq!(a, b);
            assert!(a.len() > pids.len(), "oracle never split");
        }
    }

    #[test]
    fn queue_overflow_keeps_coverage() {
        let pids = [1u32, 2, 3];
        let oracles: [&dyn Fn(u32, &CullNode) -> bool; 2] = [&hash_split, &focus_split];
        for split in oracles {
            let full = queue(&pids, split, usize::MAX, 25);
            for cap in [4usize, 8, 16, 100] {
                let q = queue(&pids, split, cap, 25);
                assert_eq!(covered(&q, pids.len(), 12), 4u128.pow(12), "cap {cap}");
                assert!(q.len() <= full.len(), "overflow may only coarsen, cap {cap}");
            }
            for rounds in [1u32, 3, 6] {
                let q = queue(&pids, split, usize::MAX, rounds);
                assert_eq!(covered(&q, pids.len(), 12), 4u128.pow(12), "rounds {rounds}");
                assert!(q.iter().all(|t| t.1 <= rounds), "rounds {rounds} bound the depth");
            }
            let d = dfs(&pids, split, 4);
            assert_eq!(covered(&d, pids.len(), 12), 4u128.pow(12), "tiny dfs stack");
        }
    }

    #[test]
    fn real_depth_never_overflows_the_shader_stack() {
        // Each split nets +3 stack entries; the shader splits at most lmax - TILE_LEVEL times, so 3 * levels + 1 <= 128.
        let levels = SHADER_MAX_LEVEL - TILE_LEVEL;
        assert!(3 * levels + 1 <= 128, "stack bound {}", 3 * levels + 1);
    }
}

#[cfg(test)]
mod trillion_scale_tests {
    use super::*;

    #[test]
    fn queue_capacity_clamps_for_huge_patch_counts() {
        assert_eq!(node_queue_capacity(u32::MAX, u32::MAX), 1 << 24);
        assert_eq!(node_queue_capacity(0, 0), 1024);
    }

    #[test]
    fn phase2_sizes_do_not_overflow_at_max() {
        let (a, b) = phase2_sizes(u32::MAX, u32::MAX, true);
        assert!(a > 0 && b == u32::MAX as u64 * 4);
    }
}
