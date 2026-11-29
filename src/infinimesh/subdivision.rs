//! Catmull-Clark refinement of quad patch meshes and polygon -> quad conversion.
//!
//! Migrated from Infinimesh `src/main.rs`: `build_mesh`, `build_mesh_ex`, `refine_mesh*`, `quad_edge_table`,
//! `refine_once_det` / `refine_once_with` / `par_collect` and their tests. Formulas are unchanged. The deterministic
//! sorted-edge-table version is the production path; the HashMap version is kept as a test reference.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use glam::Vec3;

use super::patch::{get_mid, PatchMesh as Mesh};

pub fn build_mesh(pos: Vec<Vec3>, faces: Vec<Vec<u32>>) -> Result<Mesh, String> {
    build_mesh_ex(pos, faces, true)
}

pub fn build_mesh_ex(pos: Vec<Vec3>, faces: Vec<Vec<u32>>, norm: bool) -> Result<Mesh, String> {
    build_patches(pos, faces, norm).map(refine_mesh)
}

/// `build_mesh_ex` without the final refinement: the (normalised) polygons as quad patches, n-gons split at their centre.
pub fn build_patches(mut pos: Vec<Vec3>, faces: Vec<Vec<u32>>, norm: bool) -> Result<Mesh, String> {
    if pos.is_empty() || faces.is_empty() {
        return Err("no geometry".to_string());
    }
    let mut mn = Vec3::splat(f32::MAX);
    let mut mx = Vec3::splat(f32::MIN);
    for p in &pos {
        mn = mn.min(*p);
        mx = mx.max(*p);
    }
    let center = if norm { (mn + mx) * 0.5 } else { Vec3::ZERO };
    let mut rad = 0.0f32;
    for p in &pos {
        rad = rad.max((*p - center).length());
    }
    let inv = if norm { 1.0 / rad.max(1e-12) } else { 1.0 };
    for p in pos.iter_mut() {
        *p = (*p - center) * inv;
    }

    let mut nrm = vec![Vec3::ZERO; pos.len()];
    for f in &faces {
        let mut n = Vec3::ZERO;
        for i in 0..f.len() {
            n += pos[f[i] as usize].cross(pos[f[(i + 1) % f.len()] as usize]);
        }
        for &i in f {
            nrm[i as usize] += n;
        }
    }
    for n in nrm.iter_mut() {
        let m = n.normalize_or_zero();
        *n = if m == Vec3::ZERO { Vec3::Y } else { m };
    }

    let mut map: HashMap<(u32, u32), u32> = HashMap::new();
    let mut quads: Vec<[u32; 4]> = Vec::new();
    for f in &faces {
        let n = f.len();
        if n == 4 {
            quads.push([f[0], f[1], f[2], f[3]]);
            continue;
        }
        let mut cp = Vec3::ZERO;
        let mut cn = Vec3::ZERO;
        for &i in f {
            cp += pos[i as usize];
            cn += nrm[i as usize];
        }
        cp /= n as f32;
        let cn2 = cn.normalize_or_zero();
        pos.push(cp);
        nrm.push(if cn2 == Vec3::ZERO { Vec3::Y } else { cn2 });
        let fp = (pos.len() - 1) as u32;
        let mut mids: Vec<u32> = Vec::with_capacity(n);
        for i in 0..n {
            mids.push(get_mid(&mut map, &mut pos, &mut nrm, f[i], f[(i + 1) % n]));
        }
        for i in 0..n {
            quads.push([f[i], mids[i], fp, mids[(i + n - 1) % n]]);
        }
    }
    Ok(Mesh { pos, nrm, quads })
}

pub const MIN_PATCHES: usize = 200_000; // 200k patches * 2 * 4^14 = 107T tris at level 14
pub static REFINE_MIN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MIN_PATCHES);

pub fn refine_mesh(m: Mesh) -> Mesh {
    refine_mesh_to(m, REFINE_MIN.load(Ordering::Relaxed))
}

/// Catmull-Clark steps until the mesh has at least `min_quads` quads (`refine_mesh` with an explicit target).
/// Uses the deterministic, parallel `refine_once_det`; the old HashMap version survives as `refine_mesh_to_ref` (tests).
pub fn refine_mesh_to(mut m: Mesh, min_quads: usize) -> Mesh {
    while m.quads.len() < min_quads {
        m = refine_once_det(&m);
    }
    m
}

/// Reference implementation (HashMap edge tables, serial, non-deterministic vertex order). Tests only.
#[cfg(test)]
pub fn refine_mesh_to_ref(mut m: Mesh, min_quads: usize) -> Mesh {
    while m.quads.len() < min_quads {
        let nv = m.pos.len();
        let old = std::mem::take(&mut m.quads);
        let nq = old.len();
        let oldp = m.pos.clone();
        let fpts: Vec<Vec3> = old
            .iter()
            .map(|q| (oldp[q[0] as usize] + oldp[q[1] as usize] + oldp[q[2] as usize] + oldp[q[3] as usize]) * 0.25)
            .collect();
        let mut edges: HashMap<(u32, u32), (u32, [usize; 2])> = HashMap::new();
        let mut fsum = vec![Vec3::ZERO; nv];
        let mut cnt = vec![0u32; nv];
        for (fi, q) in old.iter().enumerate() {
            for k in 0..4 {
                let a = q[k];
                let b = q[(k + 1) % 4];
                let key = if a < b { (a, b) } else { (b, a) };
                let e = edges.entry(key).or_insert((0, [fi, fi]));
                if e.0 < 2 {
                    e.1[e.0 as usize] = fi;
                }
                e.0 += 1;
                fsum[a as usize] += fpts[fi];
                cnt[a as usize] += 1;
            }
        }
        let mut rsum = vec![Vec3::ZERO; nv];
        let mut bsum = vec![Vec3::ZERO; nv];
        let mut bcnt = vec![0u32; nv];
        let mut eidx: HashMap<(u32, u32), u32> = HashMap::with_capacity(edges.len());
        let mut epos: Vec<Vec3> = Vec::with_capacity(edges.len());
        for (&(a, b), &(c, fs)) in edges.iter() {
            let pa = oldp[a as usize];
            let pb = oldp[b as usize];
            let mid = (pa + pb) * 0.5;
            rsum[a as usize] += mid;
            rsum[b as usize] += mid;
            let ep = if c == 2 {
                (pa + pb + fpts[fs[0]] + fpts[fs[1]]) * 0.25
            } else {
                bsum[a as usize] += pb;
                bsum[b as usize] += pa;
                bcnt[a as usize] += 1;
                bcnt[b as usize] += 1;
                mid
            };
            eidx.insert((a, b), (nv + nq + epos.len()) as u32);
            epos.push(ep);
        }
        let mut np: Vec<Vec3> = Vec::with_capacity(nv + nq + epos.len());
        for v in 0..nv {
            let p = oldp[v];
            let n = cnt[v] as f32;
            let pv = if bcnt[v] > 0 {
                if bcnt[v] == 2 {
                    p * 0.75 + bsum[v] * 0.125
                } else {
                    p
                }
            } else if n > 0.0 {
                let f = fsum[v] / n;
                let r = rsum[v] / n;
                (f + r * 2.0 + p * (n - 3.0)) / n
            } else {
                p
            };
            np.push(pv);
        }
        np.extend_from_slice(&fpts);
        np.extend_from_slice(&epos);
        let key = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
        let mut quads: Vec<[u32; 4]> = Vec::with_capacity(nq * 4);
        for (fi, q) in old.iter().enumerate() {
            let f = (nv + fi) as u32;
            let e01 = eidx[&key(q[0], q[1])];
            let e12 = eidx[&key(q[1], q[2])];
            let e23 = eidx[&key(q[2], q[3])];
            let e30 = eidx[&key(q[3], q[0])];
            quads.push([q[0], e01, f, e30]);
            quads.push([q[1], e12, f, e01]);
            quads.push([q[2], e23, f, e12]);
            quads.push([q[3], e30, f, e23]);
        }
        let mut nn = vec![Vec3::ZERO; np.len()];
        for q in &quads {
            let fnrm = (np[q[2] as usize] - np[q[0] as usize]).cross(np[q[3] as usize] - np[q[1] as usize]);
            for &i in q {
                nn[i as usize] += fnrm;
            }
        }
        for n in nn.iter_mut() {
            let z = n.normalize_or_zero();
            *n = if z == Vec3::ZERO { Vec3::Y } else { z };
        }
        m.pos = np;
        m.nrm = nn;
        m.quads = quads;
    }
    m
}



/// Deterministic edge table of a quad mesh. Returns (unique edges sorted by (min,max), edge id of each quad side
/// `k` = edge (q[k], q[k+1]), number of incident quad sides per edge). Replaces HashMap iteration whose order is
/// randomised per process.
#[allow(dead_code)]
pub fn quad_edge_table(quads: &[[u32; 4]]) -> (Vec<(u32, u32)>, Vec<[u32; 4]>, Vec<u8>) {
    let mut keys: Vec<(u32, u32, u32)> = Vec::with_capacity(quads.len() * 4); // (min, max, quad*4+slot)
    for (fi, q) in quads.iter().enumerate() {
        for k in 0..4 {
            let (a, b) = (q[k], q[(k + 1) % 4]);
            keys.push((a.min(b), a.max(b), (fi * 4 + k) as u32));
        }
    }
    keys.sort_unstable();
    let mut edges: Vec<(u32, u32)> = Vec::new();
    let mut count: Vec<u8> = Vec::new();
    let mut side = vec![[0u32; 4]; quads.len()];
    for &(a, b, s) in &keys {
        if edges.last() != Some(&(a, b)) {
            edges.push((a, b));
            count.push(0);
        }
        let id = edges.len() - 1;
        count[id] = count[id].saturating_add(1);
        side[(s / 4) as usize][(s % 4) as usize] = id as u32;
    }
    (edges, side, count)
}

#[cfg(test)]
mod quad_edge_table_tests {
    use super::*;

    #[test]
    fn quad_edge_table_closed_cube() {
        // cube cage: 8 vertices, 6 quads, 12 edges, every edge shared by 2 quads
        let q: Vec<[u32; 4]> = vec![[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
        let (e, side, cnt) = quad_edge_table(&q);
        assert_eq!(e.len(), 12);
        assert_eq!(e.len(), 2 * q.len());
        assert!(cnt.iter().all(|&c| c == 2));
        assert!(e.windows(2).all(|w| w[0] < w[1]), "edges must be sorted and unique");
        for (fi, qq) in q.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (qq[k], qq[(k + 1) % 4]);
                assert_eq!(e[side[fi][k] as usize], (a.min(b), a.max(b)));
            }
        }
        assert_eq!(quad_edge_table(&q), (e, side, cnt));
    }

    #[test]
    fn quad_edge_table_open_grid_has_boundary() {
        // 2x1 grid of quads: 6 vertices, 7 edges; 1 shared, 6 boundary
        let q: Vec<[u32; 4]> = vec![[0, 1, 4, 3], [1, 2, 5, 4]];
        let (e, _, cnt) = quad_edge_table(&q);
        assert_eq!(e.len(), 7);
        assert_eq!(cnt.iter().filter(|&&c| c == 2).count(), 1);
        assert_eq!(cnt.iter().filter(|&&c| c == 1).count(), 6);
    }
}

/// One Catmull-Clark step with the same formulas as the loop body of `refine_mesh_to`, but on the sorted edge table of
/// `quad_edge_table`: vertex layout [old verts | face points | edge points in sorted edge order], so the result does not
/// depend on HashMap iteration order. Edges with exactly 2 incident quad sides are interior; all others use the boundary rule.
#[allow(dead_code)]
pub fn refine_once_det(m: &Mesh) -> Mesh {
    let nth = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4).max(1);
    refine_once_with(m, nth, 4096)
}

/// `n` results of `f(0..n)` in index order, computed on up to `nth` scoped threads (serial when `nth <= 1` or `n < min_par`).
/// Results are concatenated in chunk order, so the output never depends on the thread count.
#[allow(dead_code)]
pub fn par_collect<T: Send, F: Fn(usize) -> T + Sync>(n: usize, nth: usize, min_par: usize, f: F) -> Vec<T> {
    if nth <= 1 || n < min_par.max(2) {
        return (0..n).map(&f).collect();
    }
    let chunk = (n + nth - 1) / nth;
    let f = &f;
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..n).step_by(chunk).map(|lo| sc.spawn(move || (lo..(lo + chunk).min(n)).map(f).collect::<Vec<T>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

/// `refine_once_det` with explicit thread count and parallel threshold. The per-quad / per-vertex maps run in parallel;
/// all scatter-adds stay serial in quad order, so the result is byte-identical for every `nth`.
#[allow(dead_code)]
pub fn refine_once_with(m: &Mesh, nth: usize, min_par: usize) -> Mesh {
    let (nv, nq) = (m.pos.len(), m.quads.len());
    let (edges, side, count) = quad_edge_table(&m.quads);
    let fpts: Vec<Vec3> = par_collect(nq, nth, min_par, |fi| {
        let q = &m.quads[fi];
        (m.pos[q[0] as usize] + m.pos[q[1] as usize] + m.pos[q[2] as usize] + m.pos[q[3] as usize]) * 0.25
    });
    let mut efaces = vec![[0usize; 2]; edges.len()];
    let mut efill = vec![0u8; edges.len()];
    let mut fsum = vec![Vec3::ZERO; nv];
    let mut cnt = vec![0u32; nv];
    for (fi, q) in m.quads.iter().enumerate() {
        for k in 0..4 {
            let e = side[fi][k] as usize;
            if efill[e] < 2 {
                efaces[e][efill[e] as usize] = fi;
                if efill[e] == 0 {
                    efaces[e][1] = fi;
                }
            }
            efill[e] = efill[e].saturating_add(1);
            fsum[q[k] as usize] += fpts[fi];
            cnt[q[k] as usize] += 1;
        }
    }
    let mut rsum = vec![Vec3::ZERO; nv];
    let mut bsum = vec![Vec3::ZERO; nv];
    let mut bcnt = vec![0u32; nv];
    let mut epos: Vec<Vec3> = Vec::with_capacity(edges.len());
    for (ei, &(a, b)) in edges.iter().enumerate() {
        let (pa, pb) = (m.pos[a as usize], m.pos[b as usize]);
        let mid = (pa + pb) * 0.5;
        rsum[a as usize] += mid;
        rsum[b as usize] += mid;
        if count[ei] == 2 {
            epos.push((pa + pb + fpts[efaces[ei][0]] + fpts[efaces[ei][1]]) * 0.25);
        } else {
            bsum[a as usize] += pb;
            bsum[b as usize] += pa;
            bcnt[a as usize] += 1;
            bcnt[b as usize] += 1;
            epos.push(mid);
        }
    }
    let mut np: Vec<Vec3> = par_collect(nv, nth, min_par, |v| {
        let p = m.pos[v];
        let n = cnt[v] as f32;
        if bcnt[v] > 0 {
            if bcnt[v] == 2 { p * 0.75 + bsum[v] * 0.125 } else { p }
        } else if n > 0.0 {
            (fsum[v] / n + rsum[v] / n * 2.0 + p * (n - 3.0)) / n
        } else {
            p
        }
    });
    np.reserve(nq + epos.len());
    np.extend_from_slice(&fpts);
    np.extend_from_slice(&epos);
    let quads: Vec<[u32; 4]> = par_collect(nq, nth, min_par, |fi| {
        let q = &m.quads[fi];
        let f = (nv + fi) as u32;
        let e = |k: usize| (nv + nq) as u32 + side[fi][k];
        [[q[0], e(0), f, e(3)], [q[1], e(1), f, e(0)], [q[2], e(2), f, e(1)], [q[3], e(3), f, e(2)]]
    })
    .into_iter()
    .flatten()
    .collect();
    let mut nn = vec![Vec3::ZERO; np.len()];
    let fnrms: Vec<Vec3> = par_collect(quads.len(), nth, min_par, |i| {
        let q = &quads[i];
        (np[q[2] as usize] - np[q[0] as usize]).cross(np[q[3] as usize] - np[q[1] as usize])
    });
    for (q, fnrm) in quads.iter().zip(&fnrms) {
        for &i in q {
            nn[i as usize] += *fnrm;
        }
    }
    for n in nn.iter_mut() {
        let z = n.normalize_or_zero();
        *n = if z == Vec3::ZERO { Vec3::Y } else { z };
    }
    Mesh { pos: np, nrm: nn, quads }
}

#[cfg(test)]
mod refine_once_det_tests {
    use super::*;

    fn cube(bump: bool) -> Mesh {
        let mut pos: Vec<Vec3> = (0..8).map(|i| Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 })).collect();
        if bump {
            for (i, p) in pos.iter_mut().enumerate() {
                *p += Vec3::new((i as f32 * 1.7).sin(), (i as f32 * 2.3).cos(), (i as f32 * 0.9).sin()) * 0.15;
            }
        }
        let nrm = pos.iter().map(|p| p.normalize()).collect();
        let quads = vec![[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]];
        Mesh { pos, nrm, quads }
    }

    fn keyed(m: &Mesh) -> Vec<([i64; 3], [Vec3; 4], [Vec3; 4])> {
        let mut v: Vec<_> = m
            .quads
            .iter()
            .map(|q| {
                let p = [m.pos[q[0] as usize], m.pos[q[1] as usize], m.pos[q[2] as usize], m.pos[q[3] as usize]];
                let n = [m.nrm[q[0] as usize], m.nrm[q[1] as usize], m.nrm[q[2] as usize], m.nrm[q[3] as usize]];
                let c = (p[0] + p[1] + p[2] + p[3]) * 0.25;
                ([(c.x * 1000.0).round() as i64, (c.y * 1000.0).round() as i64, (c.z * 1000.0).round() as i64], p, n)
            })
            .collect();
        v.sort_by_key(|x| x.0);
        v
    }

    #[test]
    fn refine_once_det_matches_reference_step() {
        for bump in [false, true] {
            let m = cube(bump);
            let det = refine_once_det(&m);
            let refm = refine_mesh_to_ref(cube(bump), 7); // exactly one step: 6 -> 24 quads
            assert_eq!((det.quads.len(), det.pos.len()), (refm.quads.len(), refm.pos.len()));
            let (a, b) = (keyed(&det), keyed(&refm));
            for (x, y) in a.iter().zip(b.iter()) {
                assert_eq!(x.0, y.0);
                for k in 0..4 {
                    assert!((x.1[k] - y.1[k]).length() < 1e-5, "bump={bump} position mismatch");
                    assert!((x.2[k] - y.2[k]).length() < 1e-4, "bump={bump} normal mismatch");
                }
            }
        }
    }

    #[test]
    fn refine_once_det_is_deterministic() {
        let a = refine_once_det(&refine_once_det(&cube(true)));
        let b = refine_once_det(&refine_once_det(&cube(true)));
        assert_eq!(a.quads, b.quads);
        assert!(a.pos.iter().zip(&b.pos).all(|(x, y)| x.to_array().map(f32::to_bits) == y.to_array().map(f32::to_bits)));
        assert!(a.nrm.iter().zip(&b.nrm).all(|(x, y)| x.to_array().map(f32::to_bits) == y.to_array().map(f32::to_bits)));
    }
}

#[cfg(test)]
mod refine_once_par_tests {
    use super::*;

    #[test]
    fn refine_once_par_identical_for_every_thread_count() {
        let pos: Vec<Vec3> = (0..8).map(|i| Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 }) + Vec3::new((i as f32).sin(), (i as f32 * 1.3).cos(), 0.2) * 0.1).collect();
        let nrm = pos.iter().map(|p| p.normalize()).collect();
        let mut m = Mesh { pos, nrm, quads: vec![[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]] };
        for _ in 0..3 {
            let base = refine_once_with(&m, 1, 0);
            for nth in [2usize, 3, 8] {
                let t = refine_once_with(&m, nth, 0);
                assert_eq!(t.quads, base.quads, "quads differ at {nth} threads");
                assert!(t.pos.iter().zip(&base.pos).all(|(a, b)| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits)), "pos differ at {nth} threads");
                assert!(t.nrm.iter().zip(&base.nrm).all(|(a, b)| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits)), "nrm differ at {nth} threads");
            }
            m = base;
        }
    }

    #[test]
    fn par_collect_keeps_order() {
        for n in [0usize, 1, 2, 7, 100] {
            for nth in [1usize, 2, 5, 16] {
                assert_eq!(par_collect(n, nth, 0, |i| i * 3), (0..n).map(|i| i * 3).collect::<Vec<_>>());
            }
        }
    }
}

#[cfg(test)]
mod refine_switch_tests {
    use super::*;

    fn cube() -> Mesh {
        let pos: Vec<Vec3> = (0..8).map(|i| Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 })).collect();
        let nrm = pos.iter().map(|p| p.normalize()).collect();
        Mesh { pos, nrm, quads: vec![[0, 1, 3, 2], [4, 6, 7, 5], [0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6]] }
    }

    #[test]
    fn refine_mesh_to_matches_reference_counts_and_bounds() {
        let (a, b) = (refine_mesh_to(cube(), 1000), refine_mesh_to_ref(cube(), 1000));
        assert_eq!((a.quads.len(), a.pos.len()), (b.quads.len(), b.pos.len()));
        let ext = |m: &Mesh| m.pos.iter().fold(Vec3::ZERO, |e, p| e.max(p.abs()));
        assert!((ext(&a) - ext(&b)).length() < 1e-4);
        assert!(a.quads.iter().all(|q| q.iter().all(|&i| (i as usize) < a.pos.len())));
    }

    /// Timing (not run by default): `cargo test --release refine_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn refine_timing_old_vs_new() {
        let t0 = std::time::Instant::now();
        let old = refine_mesh_to_ref(cube(), 200_000);
        let t1 = std::time::Instant::now();
        let new = refine_mesh_to(cube(), 200_000);
        let t2 = std::time::Instant::now();
        eprintln!("quads {} / {}: old {:?}, new {:?}", old.quads.len(), new.quads.len(), t1 - t0, t2 - t1);
    }
}
