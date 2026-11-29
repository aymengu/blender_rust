//! Displacement storage and CPU reference maths: f16 tile pool sizing, tile LRU, border reconciliation,
//! bicubic displacement sampling and the CPU brush write rule.
//!
//! Migrated from Infinimesh `src/main.rs`; formulas unchanged. Tile layout: (257*257 rounded to even) f16 texels, two per
//! u32, displacement along the interpolated normal scaled by the patch scale (see docs/ARCHITECTURE notes in the map).

#[cfg(test)]
use glam::Vec3;
#[cfg(test)]
use super::patch::*;

pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h >> 15) & 1) as u32;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x3ff) as u32;
    if exp == 0 {
        if mant == 0 {
            f32::from_bits(sign << 31)
        } else {
            let v = mant as f32 / 1024.0 * 2f32.powi(-14);
            if sign == 1 {
                -v
            } else {
                v
            }
        }
    } else if exp == 31 {
        f32::from_bits((sign << 31) | 0x7f80_0000 | (mant << 13))
    } else {
        f32::from_bits((sign << 31) | ((exp + 112) << 23) | (mant << 13))
    }
}

pub fn f32_to_f16(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let mant = b & 0x7f_ffff;
    if exp == 255 {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 31 {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = mant | 0x80_0000;
        let shift = (14 - e) as u32;
        let mut h = (m >> shift) as u16;
        if (m >> (shift - 1)) & 1 == 1 {
            h += 1;
        }
        return sign | h;
    }
    let mut h = sign | ((e as u16) << 10) | ((mant >> 13) as u16);
    if mant & 0x1000 != 0 {
        h = h.wrapping_add(1);
    }
    h
}

pub fn tile_max_f16(b: &[u8], tw: usize, n: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; n];
    for t in 0..n {
        let mut m = 0.0f32;
        for k in 0..tw / 2 {
            let o = t * tw + k * 2;
            m = m.max(f16_to_f32(u16::from_le_bytes([b[o], b[o + 1]])).abs());
        }
        out[t] = m;
    }
    out
}

/// Bytes of one displacement tile: (d+1)^2 f16 texels rounded up to an even count (two per u32), matching `stride` in brush.wgsl.
pub fn tile_bytes(d: u32) -> u64 {
    // 64-bit grid area like `subdiv_ccg.cc` (`int64_t grid_area = grid_size * grid_size`); u32 math wrapped for d >= 65535.
    let n = d as u64 + 1;
    (n.saturating_mul(n).saturating_add(1) & !1).saturating_mul(2)
}

/// Number of displacement tiles that fit in `budget` bytes, capped at one per patch, at least 1.
pub fn max_tiles_for(budget: u64, tile_bytes: u64, patch_count: u32) -> u32 {
    max_tiles_for_u64(budget, tile_bytes, patch_count as u64)
}

/// Same as `max_tiles_for` for patch counts beyond `u32` (trillion-polygon scenes): clamps to `u32::MAX` instead of wrapping.
pub fn max_tiles_for_u64(budget: u64, tile_bytes: u64, patch_count: u64) -> u32 {
    (budget / tile_bytes.max(1)).min(patch_count).clamp(1, u32::MAX as u64) as u32
}

/// Bytes of one tile at resolution `res` (alias of `tile_bytes`; res 256 is today's tile).
#[allow(dead_code)]
pub fn tile_bytes_for_res(res: u32) -> u64 {
    tile_bytes(res)
}

/// How many tiles of one resolution fit in `budget` bytes (no per-patch cap, may be 0).
#[allow(dead_code)]
pub fn pool_capacity(budget: u64, res: u32) -> u32 {
    (budget / tile_bytes_for_res(res).max(1)).min(u32::MAX as u64) as u32
}

/// Total bytes of a tile mix given as (resolution, count) pairs.
#[allow(dead_code)]
pub fn mix_bytes(mix: &[(u32, u32)]) -> u64 {
    mix.iter().map(|&(r, n)| tile_bytes_for_res(r).saturating_mul(n as u64)).fold(0u64, u64::saturating_add)
}

/// CPU reference for promoting a displacement tile to double resolution. `src` holds (r+1)^2 vertex samples of an r x r cell grid
/// (row-major, like a tile); the result has (2r+1)^2 samples. Even grid points are exact copies, so every border texel (and thus
/// every shared edge with a neighbouring tile) is unchanged; odd points are bilinear averages, which reproduces bilinear data exactly.
#[allow(dead_code)]
pub fn resample_double(src: &[f32], r: usize) -> Vec<f32> {
    let n = r + 1;
    assert_eq!(src.len(), n * n, "tile must hold (r+1)^2 samples");
    let m = 2 * r + 1;
    let mut out = vec![0.0f32; m * m];
    for j in 0..m {
        for i in 0..m {
            let (i0, j0) = (i / 2, j / 2);
            let (i1, j1) = ((i + 1) / 2, (j + 1) / 2);
            out[j * m + i] = 0.25 * (src[j0 * n + i0] + src[j0 * n + i1] + src[j1 * n + i0] + src[j1 * n + i1]);
        }
    }
    out
}

/// LRU model for the displacement pool (not wired): tiles carry the frame they were last used and a pin flag
/// (tiles referenced by undo slots or under the brush). `evict_candidates` returns the oldest unpinned tiles first.
#[allow(dead_code)]
#[derive(Default)]
pub struct TileLru {
    tiles: std::collections::HashMap<u32, (u64, bool)>,
}

#[allow(dead_code)]
impl TileLru {
    fn touch(&mut self, tile: u32, frame: u64) {
        let e = self.tiles.entry(tile).or_insert((frame, false));
        e.0 = e.0.max(frame);
    }

    fn set_pinned(&mut self, tile: u32, pinned: bool) {
        if let Some(e) = self.tiles.get_mut(&tile) {
            e.1 = pinned;
        }
    }

    fn remove(&mut self, tile: u32) {
        self.tiles.remove(&tile);
    }

    /// Up to `n` unpinned tiles, oldest first; ties break by lower tile index so the result is deterministic.
    fn evict_candidates(&self, n: usize) -> Vec<u32> {
        let mut v: Vec<(u64, u32)> = self.tiles.iter().filter(|(_, e)| !e.1).map(|(&t, e)| (e.0, t)).collect();
        v.sort_unstable();
        v.into_iter().take(n).map(|(_, t)| t).collect()
    }
}

/// Catmull-Rom segment between p1 and p2, mirror of `cr4` in src/shader.wgsl.
#[allow(dead_code)]
pub fn cr4_cpu(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

/// CPU mirror of `disp_tile` (with `dtex`/`crow`) in src/shader.wgsl: bicubic Catmull-Rom sample of a (d+1)^2 texel tile
/// (row major, `texels[y * (d + 1) + x]`) at `uv`, taps clamped to the tile, times the patch scale `sc`. Pure model for the
/// seam tests, not wired. Needs d >= 1 and texels.len() == (d+1)^2, otherwise returns 0.
#[allow(dead_code)]
pub fn disp_sample_cpu(texels: &[f32], d: u32, sc: f32, uv: (f32, f32)) -> f32 {
    let s = d as usize + 1;
    if d < 1 || texels.len() != s * s {
        return 0.0;
    }
    let tex = |x: i32, y: i32| texels[y.clamp(0, d as i32) as usize * s + x.clamp(0, d as i32) as usize];
    let (fx, fy) = (uv.0 * d as f32, uv.1 * d as f32);
    let x0 = (fx as u32).min(d - 1) as i32;
    let y0 = (fy as u32).min(d - 1) as i32;
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let row = |y: i32| cr4_cpu(tex(x0 - 1, y), tex(x0, y), tex(x0 + 1, y), tex(x0 + 2, y), tx);
    cr4_cpu(row(y0 - 1), row(y0), row(y0 + 1), row(y0 + 2), ty) * sc
}

/// Texel (x, y) of the i-th texel (0..=d) along tile edge `edge` of a (d+1)^2 tile. Edge order follows the `eval_pos` corners:
/// 0 = v=0 (x = i, y = 0), 1 = u=1 (x = d, y = i), 2 = v=1 (x = i, y = d), 3 = u=0 (x = 0, y = i). None for edge > 3 or i > d.
#[allow(dead_code)]
pub fn edge_texel(d: u32, edge: u32, i: u32) -> Option<(u32, u32)> {
    if i > d {
        return None;
    }
    match edge {
        0 => Some((i, 0)),
        1 => Some((d, i)),
        2 => Some((i, d)),
        3 => Some((0, i)),
        _ => None,
    }
}

/// Index along the neighbour's edge for index `i` along ours: the same index when both patches run the shared edge in the same
/// direction, `d - i` when reversed. An involution. Out of range i returns None.
#[allow(dead_code)]
pub fn neighbour_index(i: u32, d: u32, reversed: bool) -> Option<u32> {
    if i > d {
        return None;
    }
    Some(if reversed { d - i } else { i })
}

/// Largest world-space difference |a * scale_a - b * scale_b| between the texels of tile A's edge `edge_a` and tile B's edge
/// `edge_b` (both (d+1)^2 tiles). `reversed` = the shared edge runs in opposite directions in the two patches. 0 means the two
/// patches displace the shared edge identically (what `disp_tile` needs for a crack-free sculpt). None for bad sizes or edges
/// or non-finite values. Pure metric, not wired.
#[allow(dead_code)]
pub fn border_mismatch(a: &[f32], scale_a: f32, edge_a: u32, b: &[f32], scale_b: f32, edge_b: u32, d: u32, reversed: bool) -> Option<f32> {
    let s = d as usize + 1;
    if d < 1 || a.len() != s * s || b.len() != s * s {
        return None;
    }
    let mut worst = 0.0f32;
    for i in 0..=d {
        let (xa, ya) = edge_texel(d, edge_a, i)?;
        let (xb, yb) = edge_texel(d, edge_b, neighbour_index(i, d, reversed)?)?;
        let diff = (a[ya as usize * s + xa as usize] * scale_a - b[yb as usize * s + xb as usize] * scale_b).abs();
        if !diff.is_finite() {
            return None;
        }
        worst = worst.max(diff);
    }
    Some(worst)
}

/// Makes two tiles agree on a shared edge: each pair of border texels is replaced by the world-space mean
/// (a * scale_a + b * scale_b) / 2, stored back as mean / own scale. Interior texels and other edges are not touched.
/// Returns the largest |texel| of each whole tile afterwards: it can grow when the scales differ, so the caller must raise
/// `dmax` to these values. None (nothing written) for bad sizes, edges, non-positive or non-finite scales or non-finite texels.
#[allow(dead_code)]
pub fn reconcile_border(a: &mut [f32], scale_a: f32, edge_a: u32, b: &mut [f32], scale_b: f32, edge_b: u32, d: u32, reversed: bool) -> Option<(f32, f32)> {
    let s = d as usize + 1;
    if d < 1 || a.len() != s * s || b.len() != s * s || !(scale_a > 0.0 && scale_a.is_finite() && scale_b > 0.0 && scale_b.is_finite()) {
        return None;
    }
    if !a.iter().chain(b.iter()).all(|v| v.is_finite()) {
        return None;
    }
    let mut pairs = Vec::with_capacity(s);
    for i in 0..=d {
        let (xa, ya) = edge_texel(d, edge_a, i)?;
        let (xb, yb) = edge_texel(d, edge_b, neighbour_index(i, d, reversed)?)?;
        pairs.push((ya as usize * s + xa as usize, yb as usize * s + xb as usize));
    }
    for (ia, ib) in pairs {
        let mean = (a[ia] * scale_a + b[ib] * scale_b) * 0.5;
        a[ia] = mean / scale_a;
        b[ib] = mean / scale_b;
    }
    let mx = |t: &[f32]| t.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    Some((mx(a), mx(b)))
}

/// CPU mirror of the normal-mode texel write in src/brush.wgsl: `clamp(cur + strength * f / sc, -lim, lim)` with
/// `lim = min(world_limit / sc, 60000)`. `f` is the brush falloff at the texel's world position, which on a shared edge is the
/// same in both patches (eval_pos/eval_nrm on an edge only use that edge). Pure model for the seam tests, not wired.
#[allow(dead_code)]
pub fn brush_write_cpu(cur: f32, strength: f32, f: f32, sc: f32, world_limit: f32) -> f32 {
    let lim = (world_limit / sc).min(60000.0);
    (cur + strength * f / sc).clamp(-lim, lim)
}

/// SAGE: how much of a sculpted displacement tile each tessellation level misses. `tile` is `res` x `res` values (row major,
/// texel centres on the patch border, so uv = texel / (res - 1)). For level L the tile is sampled on a (2^L + 1)^2 lattice (bilinear
/// where a node falls between texels), the lattice is interpolated bilinearly back to every texel and the largest absolute
/// difference is divided by the tile's largest absolute value (so 0..=2, 2 only for a lattice that flips the sign of the peak). 0 for an all-zero or non-finite-free flat tile, 0 once the lattice
/// has at least `res - 1` cells (every texel is a node), and zeros of length `max_level + 1` (max_level capped at 12) for a bad
/// size (`res < 2` or `tile.len() != res * res`). Non-finite texels count as 0. Pure measurement, not wired.
#[allow(dead_code)]
pub fn disp_level_errors(tile: &[f32], res: usize, max_level: u32) -> Vec<f32> {
    let ml = max_level.min(12);
    let n = ml as usize + 1;
    if res < 2 || tile.len() != res * res {
        return vec![0.0; n];
    }
    let t: Vec<f32> = tile.iter().map(|&x| if x.is_finite() { x } else { 0.0 }).collect();
    let peak = t.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak <= 0.0 {
        return vec![0.0; n];
    }
    let sample = |u: f32, v: f32| -> f32 {
        let (fx, fy) = (u.clamp(0.0, 1.0) * (res - 1) as f32, v.clamp(0.0, 1.0) * (res - 1) as f32);
        let (x0, y0) = ((fx as usize).min(res - 2), (fy as usize).min(res - 2));
        let (ax, ay) = (fx - x0 as f32, fy - y0 as f32);
        let at = |x: usize, y: usize| t[y * res + x];
        let top = at(x0, y0) * (1.0 - ax) + at(x0 + 1, y0) * ax;
        let bot = at(x0, y0 + 1) * (1.0 - ax) + at(x0 + 1, y0 + 1) * ax;
        top * (1.0 - ay) + bot * ay
    };
    (0..=ml)
        .map(|l| {
            let c = 1usize << l;
            if c >= res - 1 {
                return 0.0;
            }
            let nodes: Vec<f32> = (0..(c + 1) * (c + 1)).map(|k| sample((k % (c + 1)) as f32 / c as f32, (k / (c + 1)) as f32 / c as f32)).collect();
            let mut worst = 0.0f32;
            for y in 0..res {
                for x in 0..res {
                    let (u, v) = (x as f32 / (res - 1) as f32, y as f32 / (res - 1) as f32);
                    let (ci, cj) = (((u * c as f32) as usize).min(c - 1), ((v * c as f32) as usize).min(c - 1));
                    let (fu, fv) = (u * c as f32 - ci as f32, v * c as f32 - cj as f32);
                    let nd = |a: usize, b: usize| nodes[b * (c + 1) + a];
                    let top = nd(ci, cj) * (1.0 - fu) + nd(ci + 1, cj) * fu;
                    let bot = nd(ci, cj + 1) * (1.0 - fu) + nd(ci + 1, cj + 1) * fu;
                    worst = worst.max((t[y * res + x] - (top * (1.0 - fv) + bot * fv)).abs());
                }
            }
            worst / peak
        })
        .collect()
}

#[cfg(test)]
mod disp_sample_cpu_tests {
    use super::*;

    fn tile(d: u32) -> Vec<f32> {
        let s = d as usize + 1;
        (0..s * s).map(|i| ((i * 37 % 11) as f32 - 5.0) * 0.1).collect()
    }

    #[test]
    fn lattice_points_return_the_texel_times_scale() {
        let d = 8u32;
        let t = tile(d);
        for y in 0..=d {
            for x in 0..=d {
                let v = disp_sample_cpu(&t, d, 2.5, (x as f32 / d as f32, y as f32 / d as f32));
                let want = t[(y * (d + 1) + x) as usize] * 2.5;
                assert!((v - want).abs() < 1e-5, "({x},{y}) {v} {want}");
            }
        }
    }

    #[test]
    fn constant_tile_is_constant_and_scaled() {
        let d = 4u32;
        let t = vec![0.3f32; 25];
        for (u, v) in [(0.0, 0.0), (0.37, 0.81), (1.0, 1.0), (0.5, 1.0)] {
            assert!((disp_sample_cpu(&t, d, 4.0, (u, v)) - 1.2).abs() < 1e-5);
        }
    }

    #[test]
    fn upper_edge_uses_the_last_texel_and_bad_input_is_zero() {
        let d = 4u32;
        let mut t = vec![0.0f32; 25];
        for y in 0..5 {
            t[y * 5 + 4] = 1.0;
        }
        assert!((disp_sample_cpu(&t, d, 1.0, (1.0, 0.25)) - 1.0).abs() < 1e-5);
        assert_eq!(disp_sample_cpu(&t, 0, 1.0, (0.5, 0.5)), 0.0);
        assert_eq!(disp_sample_cpu(&t[..10], d, 1.0, (0.5, 0.5)), 0.0);
    }
}

#[cfg(test)]
mod edge_texel_tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn four_edges_cover_the_border_exactly() {
        for d in [1u32, 2, 8, 256] {
            let mut set = HashSet::new();
            for e in 0..4 {
                for i in 0..=d {
                    let (x, y) = edge_texel(d, e, i).unwrap();
                    assert!(x == 0 || y == 0 || x == d || y == d);
                    set.insert((x, y));
                }
            }
            assert_eq!(set.len() as u32, 4 * d, "d {d}");
        }
    }

    #[test]
    fn corners_are_shared_by_adjacent_edges() {
        let d = 8;
        assert_eq!(edge_texel(d, 0, d), edge_texel(d, 1, 0));
        assert_eq!(edge_texel(d, 1, d), edge_texel(d, 2, d));
        assert_eq!(edge_texel(d, 2, 0), edge_texel(d, 3, d));
        assert_eq!(edge_texel(d, 3, 0), edge_texel(d, 0, 0));
    }

    #[test]
    fn reversal_is_an_involution_and_maps_ends_to_ends() {
        let d = 8;
        for i in 0..=d {
            assert_eq!(neighbour_index(i, d, false), Some(i));
            let j = neighbour_index(i, d, true).unwrap();
            assert_eq!(neighbour_index(j, d, true), Some(i));
        }
        assert_eq!(neighbour_index(0, d, true), Some(d));
        assert_eq!(neighbour_index(d, d, true), Some(0));
    }

    #[test]
    fn out_of_range_is_none() {
        assert_eq!(edge_texel(8, 4, 0), None);
        assert_eq!(edge_texel(8, 0, 9), None);
        assert_eq!(neighbour_index(9, 8, false), None);
    }
}

#[cfg(test)]
mod border_mismatch_tests {
    use super::*;

    const D: u32 = 4;

    fn ramp(k: f32) -> Vec<f32> {
        (0..25).map(|i| i as f32 * k).collect()
    }

    /// Patch A edge 1 (x = D) and patch B edge 3 (x = 0) hold the same world values when B is stored with a scale 2x smaller.
    fn pair() -> (Vec<f32>, Vec<f32>) {
        let a = ramp(0.01);
        let mut b = vec![0.0f32; 25];
        for i in 0..=D {
            b[(i * 5) as usize] = a[(i * 5 + D) as usize] * 3.0 / 1.5;
        }
        (a, b)
    }

    #[test]
    fn scale_compensated_tiles_have_zero_mismatch() {
        let (a, b) = pair();
        assert_eq!(border_mismatch(&a, 3.0, 1, &b, 1.5, 3, D, false), Some(0.0));
    }

    #[test]
    fn one_perturbed_texel_gives_exactly_that_error() {
        let (a, mut b) = pair();
        b[10] += 0.02;
        let m = border_mismatch(&a, 3.0, 1, &b, 1.5, 3, D, false).unwrap();
        assert!((m - 0.03).abs() < 1e-6, "{m}");
    }

    #[test]
    fn orientation_matters() {
        let (a, b) = pair();
        let m = border_mismatch(&a, 3.0, 1, &b, 1.5, 3, D, true).unwrap();
        assert!(m > 0.01, "{m}");
        let mut b2 = b.clone();
        for i in 0..=D {
            b2[(i * 5) as usize] = b[((D - i) * 5) as usize];
        }
        assert_eq!(border_mismatch(&a, 3.0, 1, &b2, 1.5, 3, D, true), Some(0.0));
    }

    #[test]
    fn bad_input_is_none() {
        let (a, b) = pair();
        assert_eq!(border_mismatch(&a, 3.0, 4, &b, 1.5, 3, D, false), None);
        assert_eq!(border_mismatch(&a[..10], 3.0, 1, &b, 1.5, 3, D, false), None);
        assert_eq!(border_mismatch(&a, f32::NAN, 1, &b, 1.5, 3, D, false), None);
    }
}

#[cfg(test)]
mod reconcile_border_tests {
    use super::*;

    const D: u32 = 4;

    fn tiles() -> (Vec<f32>, Vec<f32>) {
        let a: Vec<f32> = (0..25).map(|i| (i % 7) as f32 * 0.01).collect();
        let b: Vec<f32> = (0..25).map(|i| (i % 5) as f32 * -0.02).collect();
        (a, b)
    }

    #[test]
    fn mismatch_is_zero_after_and_interior_is_untouched() {
        for rev in [false, true] {
            let (mut a, mut b) = tiles();
            let (a0, b0) = (a.clone(), b.clone());
            assert!(border_mismatch(&a, 3.0, 1, &b, 1.5, 3, D, rev).unwrap() > 0.0);
            reconcile_border(&mut a, 3.0, 1, &mut b, 1.5, 3, D, rev).unwrap();
            assert!(border_mismatch(&a, 3.0, 1, &b, 1.5, 3, D, rev).unwrap() < 1e-6);
            for y in 1..D as usize {
                for x in 1..D as usize {
                    assert_eq!(a[y * 5 + x], a0[y * 5 + x]);
                    assert_eq!(b[y * 5 + x], b0[y * 5 + x]);
                }
            }
        }
    }

    #[test]
    fn idempotent() {
        let (mut a, mut b) = tiles();
        reconcile_border(&mut a, 3.0, 1, &mut b, 1.5, 3, D, true).unwrap();
        let (a1, b1) = (a.clone(), b.clone());
        reconcile_border(&mut a, 3.0, 1, &mut b, 1.5, 3, D, true).unwrap();
        for i in 0..25 {
            assert!((a[i] - a1[i]).abs() < 1e-7 && (b[i] - b1[i]).abs() < 1e-7);
        }
    }

    #[test]
    fn returned_max_is_exact_and_equal_scales_never_grow_it() {
        let (mut a, mut b) = tiles();
        let before = (a.iter().fold(0.0f32, |m, v| m.max(v.abs())), b.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        let (ma, mb) = reconcile_border(&mut a, 2.0, 0, &mut b, 2.0, 2, D, false).unwrap();
        assert_eq!(ma, a.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        assert_eq!(mb, b.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        assert!(ma <= before.0.max(before.1) + 1e-7 && mb <= before.0.max(before.1) + 1e-7);
    }

    #[test]
    fn bad_input_writes_nothing() {
        let (mut a, mut b) = tiles();
        let (a0, b0) = (a.clone(), b.clone());
        assert!(reconcile_border(&mut a, 0.0, 1, &mut b, 1.5, 3, D, false).is_none());
        assert!(reconcile_border(&mut a, 1.0, 9, &mut b, 1.5, 3, D, false).is_none());
        assert!(reconcile_border(&mut a[..9].to_vec(), 1.0, 1, &mut b, 1.5, 3, D, false).is_none());
        assert_eq!((a, b), (a0, b0));
    }
}


#[cfg(test)]
mod tile_size_tests {
    use super::*;

    #[test]
    fn matches_old_formula() {
        for d in [1u32, 2, 3, 7, 8, 63, 128, 255, 256, 257] {
            assert_eq!(tile_bytes(d), (((d + 1) * (d + 1) + 1) / 2 * 4) as u64, "d {d}");
        }
    }

    #[test]
    fn multiple_of_four_and_holds_all_texels() {
        for d in 1..300u32 {
            let b = tile_bytes(d);
            assert_eq!(b % 4, 0);
            assert!(b >= ((d + 1) * (d + 1)) as u64 * 2);
        }
    }

    #[test]
    fn brush_shader_uses_even_stride() {
        assert!(include_str!("shaders/brush.wgsl").contains("(texels + 1u) & ~1u"));
    }
}

#[cfg(test)]
mod max_tiles_tests {
    use super::*;

    #[test]
    fn about_8k_tiles_per_gib_at_d256() {
        let n = max_tiles_for(1024 << 20, tile_bytes(256), 1_000_000);
        assert!((8000..8300).contains(&n), "{n}");
    }

    #[test]
    fn capped_by_patch_count_and_never_zero() {
        assert_eq!(max_tiles_for(1 << 30, tile_bytes(256), 100), 100);
        assert_eq!(max_tiles_for(0, tile_bytes(256), 100), 1);
        assert_eq!(max_tiles_for(1 << 30, tile_bytes(256), 0), 1);
    }
}

#[cfg(test)]
mod huge_size_tests {
    use super::*;

    #[test]
    fn today_tile_unchanged_and_huge_res_does_not_wrap() {
        assert_eq!(tile_bytes(256), 257 * 257 * 2 + 2);
        assert!(tile_bytes(70_000) > tile_bytes(65_535));
        assert_eq!(tile_bytes(u32::MAX), u64::MAX);
        assert_eq!(tile_bytes(1 << 30), (((1u64 << 30) + 1).pow(2) + 1 & !1) * 2);
    }

    #[test]
    fn mix_bytes_saturates() {
        assert_eq!(mix_bytes(&[(u32::MAX, u32::MAX), (u32::MAX, u32::MAX)]), u64::MAX);
        assert_eq!(mix_bytes(&[(256, 2)]), 2 * tile_bytes(256));
    }
}

#[cfg(test)]
mod patch_count_limit_tests {
    use super::*;

    #[test]
    fn huge_patch_counts_clamp_and_never_wrap_to_zero() {
        let tb = tile_bytes(256);
        assert_eq!(max_tiles_for_u64(u64::MAX, tb, 1u64 << 40), u32::MAX);
        assert_eq!(max_tiles_for_u64(u64::MAX, tb, (1u64 << 32) + 5), u32::MAX);
        assert_eq!(max_tiles_for_u64(0, tb, 1u64 << 40), 1);
    }

    #[test]
    fn u32_wrapper_unchanged() {
        let tb = tile_bytes(256);
        assert_eq!(max_tiles_for(tb * 10, tb, 100), 10);
        assert_eq!(max_tiles_for(tb * 10, tb, 3), 3);
        assert_eq!(max_tiles_for(1, tb, 0), 1);
    }
}
