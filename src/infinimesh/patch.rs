//! Quad-patch representation: CPU mesh of quads with per-vertex normals, GPU struct layouts and patch bounds.
//!
//! Migrated from Infinimesh `src/main.rs` (consts, `Uniforms`, `PBGpu`, `BrushU`, `Mesh`, `PatchCpu`, `get_mid`,
//! `MeshRef`, `build_bounds`, `make_cdata`, `face_sums`). Algorithms and field order are unchanged; `Mesh` is renamed
//! `PatchMesh` to avoid clashing with `crate::mesh::Mesh`. The `Uniforms` field order must match `struct U` in
//! `shaders/common.wgsl`.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

pub const NL: usize = 10; // tile LOD levels 0..=9 (grid 1..512 per tile edge)
pub const MAX_LEVEL: usize = 10000; // user-facing subdivision level
pub const SHADER_MAX_LEVEL: usize = 24; // deepest level the f32 GPU path can resolve exactly
pub const IDX_MAX: usize = 9; // levels above this are drawn non-indexed (procedural indices)
pub const TILE_LEVEL: usize = 9;
pub const LIST_CAP: u32 = 262_144;
pub const NEAR: f32 = 1e-4;
pub const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;
pub const SPH_P: i32 = 200; // sphere: 6*200*200 = 240000 patches -> 129T tris at level 14
pub const NOISE_AMP: f32 = 0.03;
pub const DISP_CLAMP: f32 = 0.3;
pub const OVERLAY_CAP: usize = 524_288;
pub const STAT_BASE: usize = 50;
pub const ARGS_U32: usize = 56;
pub const NO_TILE: u32 = 0xFFFF_FFFF;
pub const UNDO_SLOTS: u32 = 256;
pub const BRUSH_PATCH_CAP: usize = 1500;
pub const QUAD_BUDGET: f64 = 1_000_000.0;
pub const MIN_CAM_DIST: f64 = 1e-30;
pub const MIN_SURF: f64 = 1e-30;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub prev_vp: [[f32; 4]; 4],
    pub planes: [[f32; 4]; 5],
    pub cam: [f32; 4],
    pub screen: [f32; 4],
    pub proj: [f32; 4],
    pub cfg0: [f32; 4],
    pub cfg1: [f32; 4],
    pub cfg2: [f32; 4],
    pub cfg3: [f32; 4],
    pub vpr: [f32; 4],
    /// x = patch blend for `eval_pos` (0.75 default, see `blend_for`), yzw reserved (0)
    pub cfg4: [f32; 4],
}


#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PBGpu {
    pub c: [f32; 4],
    pub cone: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct BrushU {
    pub pos: [f32; 4],
    pub p: [f32; 4],
    pub rx: [f32; 4],
    pub ry: [f32; 4],
    pub fw: [f32; 4],
}

// ---------------------------------------------------------------------------------------------
// Mesh data (CPU side)
// ---------------------------------------------------------------------------------------------

pub struct PatchMesh {
    pub pos: Vec<Vec3>,
    pub nrm: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
}

pub struct PatchCpu {
    pub center: Vec3,
    pub radius: f32,
}

pub fn get_mid(map: &mut HashMap<(u32, u32), u32>, pos: &mut Vec<Vec3>, nrm: &mut Vec<Vec3>, a: u32, b: u32) -> u32 {
    let key = if a < b { (a, b) } else { (b, a) };
    if let Some(&i) = map.get(&key) {
        return i;
    }
    let p = (pos[a as usize] + pos[b as usize]) * 0.5;
    let n = (nrm[a as usize] + nrm[b as usize]).normalize_or_zero();
    let n = if n == Vec3::ZERO { nrm[a as usize] } else { n };
    pos.push(p);
    nrm.push(n);
    let i = (pos.len() - 1) as u32;
    map.insert(key, i);
    i
}


pub struct MeshRef<'a> {
    pub pos: &'a [Vec3],
    pub nrm: &'a [Vec3],
    pub quads: &'a [[u32; 4]],
}

pub fn build_bounds(m: MeshRef) -> (Vec<PBGpu>, Vec<PatchCpu>) {
    let mut gpu = Vec::with_capacity(m.quads.len());
    let mut cpu = Vec::with_capacity(m.quads.len());
    for q in m.quads.iter() {
        let p = [
            m.pos[q[0] as usize],
            m.pos[q[1] as usize],
            m.pos[q[2] as usize],
            m.pos[q[3] as usize],
        ];
        let n = [
            m.nrm[q[0] as usize],
            m.nrm[q[1] as usize],
            m.nrm[q[2] as usize],
            m.nrm[q[3] as usize],
        ];
        let c = (p[0] + p[1] + p[2] + p[3]) * 0.25;
        let mut rad = 0.0f32;
        for k in 0..4 {
            rad = rad.max((p[k] - c).length());
        }
        rad = rad * 1.25 + 1e-30;
        let gn = (p[2] - p[0]).cross(p[3] - p[1]).normalize_or_zero();
        let axis = (n[0] + n[1] + n[2] + n[3] + gn).normalize_or_zero();
        let mut sinc = 1.0f32;
        if axis != Vec3::ZERO {
            let mut mind = 1.0f32;
            for v in [n[0], n[1], n[2], n[3], gn] {
                if v != Vec3::ZERO {
                    mind = mind.min(axis.dot(v));
                }
            }
            if mind > 0.0 {
                sinc = (1.0 - mind * mind).max(0.0).sqrt();
            }
        }
        gpu.push(PBGpu { c: [c.x, c.y, c.z, rad], cone: [axis.x, axis.y, axis.z, sinc] });
        cpu.push(PatchCpu { center: c, radius: rad });
    }
    (gpu, cpu)
}


// ---------------------------------------------------------------------------------------------
// GPU mesh
// ---------------------------------------------------------------------------------------------


pub fn make_cdata(pb_cpu: &[PatchCpu]) -> Vec<[f32; 4]> {
    let mut cdata: Vec<[f32; 4]> = Vec::new();
    for chunk in pb_cpu.chunks(64) {
        let mut c = Vec3::ZERO;
        for p in chunk {
            c += p.center;
        }
        c /= chunk.len() as f32;
        let mut r = 0.0f32;
        for p in chunk {
            r = r.max((p.center - c).length() + p.radius);
        }
        cdata.push([c.x, c.y, c.z, r * 1.01 + 1e-30]);
    }
    cdata
}

pub fn face_sums(pos: &[Vec3], quads: &[[u32; 4]]) -> Vec<Vec3> {
    let mut nn = vec![Vec3::ZERO; pos.len()];
    for q in quads {
        let f = (pos[q[2] as usize] - pos[q[0] as usize]).cross(pos[q[3] as usize] - pos[q[1] as usize]);
        for &i in q {
            nn[i as usize] += f;
        }
    }
    nn
}

// ---- CPU patch surface (Infinimesh main.rs): mirrors eval_pos/eval_nrm in shaders/common.wgsl ----

/// Bilinear weights of a quad corner order (0,0) (1,0) (1,1) (0,1), as in `eval_pos` of src/common.wgsl.
#[allow(dead_code)]
pub fn quad_weights(uv: (f32, f32)) -> [f32; 4] {
    let (u, v) = uv;
    [(1.0 - u) * (1.0 - v), u * (1.0 - v), u * v, (1.0 - u) * v]
}

/// CPU mirror of `eval_pos` in src/common.wgsl: bilinear point blended 0.75 towards the average of its projections onto the
/// four corner tangent planes. Keep identical to the WGSL (reference for tests and the limit-surface error metric).
#[allow(dead_code)]
pub fn eval_pos_cpu(p: &[Vec3; 4], n: &[Vec3; 4], uv: (f32, f32)) -> Vec3 {
    eval_pos_blend_cpu(p, n, uv, 0.75)
}

/// `eval_pos_cpu` with an explicit blend factor (0 = bilinear, 1 = full tangent-plane projection average).
#[allow(dead_code)]
pub fn eval_pos_blend_cpu(p: &[Vec3; 4], n: &[Vec3; 4], uv: (f32, f32), blend: f32) -> Vec3 {
    let w = quad_weights(uv);
    let b = p[0] * w[0] + p[1] * w[1] + p[2] * w[2] + p[3] * w[3];
    let mut ph = Vec3::ZERO;
    for i in 0..4 {
        ph += (b - (b - p[i]).dot(n[i]) * n[i]) * w[i];
    }
    b.lerp(ph, blend)
}

/// Patch blend selected by the default-off SAGE toggle: 0.75 (the shader's value) when off, 0.25 when on
/// (DECISIONS #216: 11-19% lower position error against the Catmull-Clark limit surface).
#[allow(dead_code)]
pub fn blend_for(low: bool) -> f32 {
    if low { 0.25 } else { 0.75 }
}

/// `Uniforms::cfg4` for the blend toggle: x = `blend_for(low)`, the rest reserved (0).
#[allow(dead_code)]
pub fn cfg4_for(low: bool) -> [f32; 4] {
    [blend_for(low), 0.0, 0.0, 0.0]
}

/// CPU mirror of `eval_nrm` in src/common.wgsl: normalised bilinear blend of the corner normals.
#[allow(dead_code)]
pub fn eval_nrm_cpu(n: &[Vec3; 4], uv: (f32, f32)) -> Vec3 {
    let w = quad_weights(uv);
    (n[0] * w[0] + n[1] * w[1] + n[2] * w[2] + n[3] * w[3]).normalize()
}

/// CPU mirror of `patch_s` in src/common.wgsl: largest absolute component of the two diagonals.
#[allow(dead_code)]
pub fn patch_s_cpu(p: &[Vec3; 4]) -> f32 {
    let d0 = (p[2] - p[0]).abs();
    let d1 = (p[3] - p[1]).abs();
    d0.max_element().max(d1.max_element()) + 1e-30
}

/// Geometric error of `eval_pos_blend_cpu` against a reference surface (the limit surface or a known shape) sampled on an
/// (grid+1)^2 uv lattice: returns (max, rms) distance divided by `patch_s_cpu` so patches of any size compare. Non-finite samples
/// are skipped; no usable sample gives (0, 0). Pure metric for choosing blend factors, not wired.
#[allow(dead_code)]
pub fn patch_geom_error(p: &[Vec3; 4], n: &[Vec3; 4], blend: f32, grid: usize, reference: &dyn Fn((f32, f32)) -> Vec3) -> (f32, f32) {
    let g = grid.max(1);
    let (mut mx, mut sum, mut cnt) = (0.0f64, 0.0f64, 0usize);
    for j in 0..=g {
        for i in 0..=g {
            let uv = (i as f32 / g as f32, j as f32 / g as f32);
            let d = (eval_pos_blend_cpu(p, n, uv, blend) - reference(uv)).length() as f64;
            if d.is_finite() {
                mx = mx.max(d);
                sum += d * d;
                cnt += 1;
            }
        }
    }
    if cnt == 0 {
        return (0.0, 0.0);
    }
    let sc = patch_s_cpu(p) as f64;
    (
        if sc.is_finite() { (mx / sc) as f32 } else { 0.0 },
        if sc.is_finite() { ((sum / cnt as f64).sqrt() / sc) as f32 } else { 0.0 },
    )
}

/// Blend factor candidates for `best_blend`; 0.75 (the shader's current value) is the tie winner.
#[allow(dead_code)]
pub const BLEND_CANDIDATES: [f32; 5] = [0.75, 0.0, 0.25, 0.5, 1.0];

/// Blend factor in `BLEND_CANDIDATES` with the smallest max error from `patch_geom_error`; a candidate must be better by more
/// than 1e-6 to displace an earlier one, so ties keep 0.75. Pure helper for the limit-surface work, not wired.
#[allow(dead_code)]
pub fn best_blend(p: &[Vec3; 4], n: &[Vec3; 4], grid: usize, reference: &dyn Fn((f32, f32)) -> Vec3) -> f32 {
    let mut best = BLEND_CANDIDATES[0];
    let mut best_e = patch_geom_error(p, n, best, grid, reference).0;
    for &b in &BLEND_CANDIDATES[1..] {
        let e = patch_geom_error(p, n, b, grid, reference).0;
        if e < best_e - 1e-6 {
            best = b;
            best_e = e;
        }
    }
    best
}

#[cfg(test)]
mod eval_pos_cpu_tests {
    use super::*;

    fn patch() -> ([Vec3; 4], [Vec3; 4]) {
        let p = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.2), Vec3::new(1.1, 1.0, 0.5), Vec3::new(0.0, 1.0, 0.1)];
        let n = [
            Vec3::new(0.1, 0.0, 1.0).normalize(),
            Vec3::new(-0.2, 0.1, 1.0).normalize(),
            Vec3::new(-0.1, -0.2, 1.0).normalize(),
            Vec3::new(0.2, -0.1, 1.0).normalize(),
        ];
        (p, n)
    }

    #[test]
    fn corners_return_corner_positions() {
        let (p, n) = patch();
        for (i, uv) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().enumerate() {
            assert!((eval_pos_cpu(&p, &n, uv) - p[i]).length() < 1e-6);
        }
    }

    #[test]
    fn edge_depends_only_on_its_two_corners() {
        let (p, n) = patch();
        let mut p2 = p;
        let mut n2 = n;
        p2[2] = Vec3::new(5.0, 7.0, -3.0);
        p2[3] = Vec3::new(-4.0, 2.0, 9.0);
        n2[2] = Vec3::new(1.0, 0.0, 0.0);
        n2[3] = Vec3::new(0.0, 1.0, 0.0);
        for k in 0..=8 {
            let t = k as f32 / 8.0;
            assert!((eval_pos_cpu(&p, &n, (t, 0.0)) - eval_pos_cpu(&p2, &n2, (t, 0.0))).length() < 1e-6);
            assert!((eval_nrm_cpu(&n, (t, 0.0)) - eval_nrm_cpu(&n2, (t, 0.0))).length() < 1e-6);
        }
    }

    #[test]
    fn shared_edge_of_two_patches_agrees() {
        let (p, n) = patch();
        // Neighbour shares edge p[1]-p[2] but traverses it in the opposite direction (its edge v=0 runs p[2] -> p[1]).
        let q = [p[2], p[1], Vec3::new(2.0, 0.0, 0.3), Vec3::new(2.2, 1.0, 0.4)];
        let m = [n[2], n[1], Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.1, 0.1, 1.0).normalize()];
        for k in 0..=8 {
            let t = k as f32 / 8.0;
            let a = eval_pos_cpu(&p, &n, (1.0, t));
            let b = eval_pos_cpu(&q, &m, (1.0 - t, 0.0));
            assert!((a - b).length() < 1e-5, "t={t}");
        }
    }
}

#[cfg(test)]
mod blend_for_tests {
    use super::*;

    #[test]
    fn blend_for_values() {
        assert_eq!(blend_for(false), 0.75);
        assert_eq!(blend_for(true), 0.25);
    }

    #[test]
    fn blend_for_shared_edge_is_identical_from_both_patches() {
        let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let (p0, p1) = (v(0.0, 0.0, 0.1), v(1.0, 0.0, -0.05));
        let (n0, n1) = (v(0.1, 0.2, 1.0).normalize(), v(-0.2, 0.1, 1.0).normalize());
        // A: edge p0->p1 along v = 0; B: same edge walked p1->p0, other corners and normals unrelated
        let a = ([p0, p1, v(1.0, 1.0, 0.3), v(0.0, 1.0, 0.0)], [n0, n1, v(0.0, 0.5, 1.0).normalize(), v(0.3, 0.0, 1.0).normalize()]);
        let b = ([p1, p0, v(0.0, -1.0, -0.2), v(1.0, -1.0, 0.4)], [n1, n0, v(0.4, -0.2, 1.0).normalize(), v(-0.5, 0.1, 1.0).normalize()]);
        for low in [false, true] {
            for k in 0..=8 {
                let t = k as f32 / 8.0;
                let pa = eval_pos_blend_cpu(&a.0, &a.1, (t, 0.0), blend_for(low));
                let pb = eval_pos_blend_cpu(&b.0, &b.1, (1.0 - t, 0.0), blend_for(low));
                assert!((pa - pb).length() < 1e-6, "low={low} t={t}: {pa:?} vs {pb:?}");
            }
        }
    }
}



#[cfg(test)]
mod patch_geom_error_tests {
    use super::*;

    fn sphere_patch(lo: (f32, f32), hi: (f32, f32)) -> ([Vec3; 4], [Vec3; 4], impl Fn((f32, f32)) -> Vec3) {
        let pt = |u: f32, v: f32| Vec3::new(0.3 + 0.8 * u, -0.4 + 0.8 * v, 1.0).normalize();
        let c = [(lo.0, lo.1), (hi.0, lo.1), (hi.0, hi.1), (lo.0, hi.1)].map(|(u, v)| pt(u, v));
        let r = move |uv: (f32, f32)| pt(lo.0 + (hi.0 - lo.0) * uv.0, lo.1 + (hi.1 - lo.1) * uv.1);
        (c, c, r)
    }

    #[test]
    fn flat_patch_has_zero_error() {
        let p = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        let n = [Vec3::Z; 4];
        let bil = |uv: (f32, f32)| Vec3::new(uv.0, uv.1, 0.0);
        let (mx, rms) = patch_geom_error(&p, &n, 0.75, 8, &bil);
        assert!(mx < 1e-6 && rms < 1e-6, "{mx} {rms}");
    }

    #[test]
    fn refining_a_sphere_patch_reduces_the_error() {
        let (p, n, r) = sphere_patch((0.0, 0.0), (1.0, 1.0));
        let (pc, nc, rc) = sphere_patch((0.0, 0.0), (0.5, 0.5));
        let (e0, _) = patch_geom_error(&p, &n, 0.75, 8, &r);
        let (e1, _) = patch_geom_error(&pc, &nc, 0.75, 8, &rc);
        assert!(e0 > 0.0 && e1 < e0, "{e0} {e1}");
    }

    #[test]
    fn tangent_blend_beats_plain_bilinear_on_a_sphere() {
        let (p, n, r) = sphere_patch((0.0, 0.0), (1.0, 1.0));
        let (e_bil, _) = patch_geom_error(&p, &n, 0.0, 8, &r);
        let (e_blend, _) = patch_geom_error(&p, &n, 0.75, 8, &r);
        assert!(e_blend < e_bil, "{e_blend} {e_bil}");
    }

    #[test]
    fn degenerate_input_is_finite() {
        let p = [Vec3::ZERO; 4];
        let n = [Vec3::ZERO; 4];
        let (mx, rms) = patch_geom_error(&p, &n, 0.75, 4, &|_| Vec3::ZERO);
        assert!(mx.is_finite() && rms.is_finite());
        let nan = patch_geom_error(&p, &n, 0.75, 4, &|_| Vec3::NAN);
        assert_eq!(nan, (0.0, 0.0));
    }
}

#[cfg(test)]
mod best_blend_tests {
    use super::*;

    #[test]
    fn flat_patch_keeps_the_current_blend() {
        let p = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        let n = [Vec3::Z; 4];
        let bil = |uv: (f32, f32)| Vec3::new(uv.0, uv.1, 0.0);
        assert_eq!(best_blend(&p, &n, 8, &bil), 0.75);
    }

    #[test]
    fn sphere_patch_is_never_worse_than_the_default() {
        let pt = |u: f32, v: f32| Vec3::new(0.3 + 0.8 * u, -0.4 + 0.8 * v, 1.0).normalize();
        let c = [pt(0.0, 0.0), pt(1.0, 0.0), pt(1.0, 1.0), pt(0.0, 1.0)];
        let r = |uv: (f32, f32)| pt(uv.0, uv.1);
        let b = best_blend(&c, &c, 8, &r);
        assert!(BLEND_CANDIDATES.contains(&b));
        let e_b = patch_geom_error(&c, &c, b, 8, &r).0;
        let e_d = patch_geom_error(&c, &c, 0.75, 8, &r).0;
        assert!(e_b <= e_d, "{e_b} {e_d}");
    }

    #[test]
    fn degenerate_input_returns_default() {
        let z = [Vec3::ZERO; 4];
        assert_eq!(best_blend(&z, &z, 4, &|_| Vec3::NAN), 0.75);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_quad() -> (Vec<Vec3>, Vec<Vec3>, Vec<[u32; 4]>) {
        let pos = vec![Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0)];
        (pos, vec![Vec3::Z; 4], vec![[0, 1, 2, 3]])
    }

    #[test]
    fn gpu_struct_sizes_match_wgsl_layout() {
        // 16 + 16 mat4 floats, 5 planes, then nine vec4s (cam, screen, proj, cfg0..3, vpr, cfg4)
        assert_eq!(std::mem::size_of::<Uniforms>(), (32 + 20 + 36) * 4);
        assert_eq!(std::mem::size_of::<PBGpu>(), 32);
        assert_eq!(std::mem::size_of::<BrushU>(), 80);
    }

    #[test]
    fn flat_quad_bounds_have_a_zero_angle_cone() {
        let (pos, nrm, quads) = unit_quad();
        let (gpu, cpu) = build_bounds(MeshRef { pos: &pos, nrm: &nrm, quads: &quads });
        assert_eq!(gpu.len(), 1);
        assert_eq!(cpu[0].center, Vec3::ZERO);
        let expect_r = 2.0f32.sqrt() * 1.25;
        assert!((gpu[0].c[3] - expect_r).abs() < 1e-5, "radius is the 1.25 padded corner distance");
        assert_eq!(&gpu[0].cone[..3], &[0.0, 0.0, 1.0]);
        assert!(gpu[0].cone[3].abs() < 1e-6, "all normals agree, so sin(cone angle) is 0");
    }

    #[test]
    fn make_cdata_groups_64_patches_and_bounds_them() {
        let cpu: Vec<PatchCpu> = (0..130).map(|i| PatchCpu { center: Vec3::new(i as f32, 0.0, 0.0), radius: 0.5 }).collect();
        let c = make_cdata(&cpu);
        assert_eq!(c.len(), 3);
        for (k, chunk) in cpu.chunks(64).enumerate() {
            for p in chunk {
                let d = (p.center - Vec3::new(c[k][0], c[k][1], c[k][2])).length() + p.radius;
                assert!(d <= c[k][3], "coarse sphere must contain every patch sphere");
            }
        }
    }

    #[test]
    fn get_mid_is_shared_by_both_edge_directions() {
        let (mut pos, mut nrm, _) = unit_quad();
        let mut map = HashMap::new();
        let a = get_mid(&mut map, &mut pos, &mut nrm, 0, 1);
        let b = get_mid(&mut map, &mut pos, &mut nrm, 1, 0);
        assert_eq!(a, b);
        assert_eq!(pos.len(), 5);
        assert_eq!(pos[a as usize], Vec3::new(0.0, -1.0, 0.0));
    }

    #[test]
    fn face_sums_accumulate_the_diagonal_cross_on_every_corner() {
        let (pos, _, quads) = unit_quad();
        let s = face_sums(&pos, &quads);
        for v in s {
            assert_eq!(v, Vec3::new(0.0, 0.0, 8.0));
        }
    }
}
