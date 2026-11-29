//! The smoothing filters of `sculpt.mesh_filter` (`editors/sculpt_paint/mesh/sculpt_filter_mesh.cc`):
//! `calc_smooth_filter`, `calc_relax_filter`, `calc_surface_smooth_filter` and `calc_enhance_details_filter`, on
//! the kernels of the brushes (`sculpt_relax`, `sculpt_surface_smooth`).
//! Smooth and Relax are continuous (`sculpt_mesh_filter_is_continuous`): every mouse move applies them once more
//! to the current positions. Surface Smooth and Enhance Details restore the start positions first
//! (`restore_position_from_undo_step`), so they work on `orig`.
//! Deviations: hidden faces do not cut neighbours, automasking, axis locks and symmetry clipping are not applied.

use crate::mesh::{add, scale, sub, Mesh, V3};
use crate::sculpt_surface_smooth::{displace_step, laplacian_step};
use std::collections::HashMap;

/// `surface_smooth_shape_preservation` / `surface_smooth_current_vertex` defaults of the operator.
pub const SURFACE_SMOOTH_SHAPE_PRESERVATION: f32 = 0.5;
pub const SURFACE_SMOOTH_CURRENT_VERTEX: f32 = 0.5;

/// The neighbours of every vertex (`calc_vert_neighbors`) and, for boundary vertices, only those across a boundary
/// edge (`calc_vert_neighbors_interior`).
pub struct Neighbors {
    pub all: Vec<Vec<usize>>,
    pub interior: Vec<Vec<usize>>,
    pub boundary: Vec<bool>,
}

pub fn neighbors(mesh: &Mesh) -> Neighbors {
    let n = mesh.verts.len();
    let mut edge_faces: HashMap<(usize, usize), u32> = HashMap::new();
    let mut all = vec![Vec::new(); n];
    for f in &mesh.faces {
        for k in 0..f.len() {
            let (a, b) = (f[k] as usize, f[(k + 1) % f.len()] as usize);
            *edge_faces.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            for (x, y) in [(a, b), (b, a)] {
                if !all[x].contains(&y) {
                    all[x].push(y);
                }
            }
        }
    }
    let on_boundary = |a: usize, b: usize| edge_faces.get(&(a.min(b), a.max(b))).is_some_and(|&c| c < 2);
    let boundary: Vec<bool> = (0..n).map(|v| all[v].iter().any(|&u| on_boundary(v, u))).collect();
    let interior = (0..n).map(|v| if boundary[v] { all[v].iter().copied().filter(|&u| on_boundary(v, u)).collect() } else { all[v].clone() }).collect();
    Neighbors { all, interior, boundary }
}

/// `neighbor_data_average_mesh_check_loose`: the mean of `src` over the neighbours, `src[i]` itself without any.
fn average_check_loose(src: &[V3], neighbors: &[Vec<usize>]) -> Vec<V3> {
    neighbors
        .iter()
        .enumerate()
        .map(|(i, n)| if n.is_empty() { src[i] } else { n.iter().fold([0.0; 3], |acc, &j| add(acc, scale(src[j], 1.0 / n.len() as f32))) })
        .collect()
}

/// `calc_smooth_filter`: towards the mean of the interior neighbours, factors clamped to -1..1 (negative pushes
/// away).
pub fn smooth(pos: &[V3], nb: &Neighbors, factors: &[f32]) -> Vec<V3> {
    let avg = average_check_loose(pos, &nb.interior);
    (0..pos.len()).map(|i| add(pos[i], scale(sub(avg[i], pos[i]), factors[i].clamp(-1.0, 1.0)))).collect()
}

/// `calc_relax_filter`: `calc_relaxed_translations_faces` with factors clamped to 0..1.
pub fn relax(pos: &[V3], faces: &[Vec<u32>], nb: &Neighbors, factors: &[f32]) -> Vec<V3> {
    let normals = Mesh { verts: pos.to_vec(), faces: faces.to_vec() }.vertex_normals();
    (0..pos.len())
        .map(|i| {
            let used: Vec<V3> = nb.interior[i].iter().map(|&j| pos[j]).collect();
            let t = crate::sculpt_relax::relaxed_translation(pos[i], normals[i], nb.all[i].len(), &used, nb.boundary[i], factors[i].clamp(0.0, 1.0));
            add(pos[i], t)
        })
        .collect()
}

/// `calc_surface_smooth_filter`: the Laplacian step on the start positions, then the displacement step with the
/// neighbour mean of the Laplacian displacements; factors clamped to 0..1.
pub fn surface_smooth(orig: &[V3], nb: &Neighbors, factors: &[f32], alpha: f32, beta: f32) -> Vec<V3> {
    let f: Vec<f32> = factors.iter().map(|f| f.clamp(0.0, 1.0)).collect();
    let avg = average_check_loose(orig, &nb.all);
    let (lap, trans) = laplacian_step(orig, orig, &avg, alpha);
    let mut pos: Vec<V3> = (0..orig.len()).map(|i| add(orig[i], scale(trans[i], f[i]))).collect();
    let avg_lap = average_check_loose(&lap, &nb.all);
    for (i, d) in displace_step(&lap, &avg_lap, beta).into_iter().enumerate() {
        pos[i] = add(pos[i], scale(d, f[i]));
    }
    pos
}

/// `calc_enhance_details_filter`: the start positions moved by `-|strength| * factor` times the detail direction
/// (`calc_smooth_translations` at invoke: neighbour mean minus position), so away from the smoothed surface.
pub fn enhance_details(orig: &[V3], nb: &Neighbors, factors: &[f32]) -> Vec<V3> {
    let avg = average_check_loose(orig, &nb.all);
    (0..orig.len()).map(|i| add(orig[i], scale(sub(avg[i], orig[i]), -factors[i].abs()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5 x 5 grid in the xy plane with the z of every other vertex raised (a bumpy surface).
    pub fn bumpy() -> Mesh {
        let n = 5;
        let verts = (0..n * n).map(|i| [(i % n) as f32, (i / n) as f32, if (i % n + i / n) % 2 == 0 { 0.2 } else { 0.0 }]).collect();
        let faces = (0..n - 1).flat_map(|y| (0..n - 1).map(move |x| vec![(y * n + x) as u32, (y * n + x + 1) as u32, ((y + 1) * n + x + 1) as u32, ((y + 1) * n + x) as u32])).collect();
        Mesh { verts, faces }
    }

    pub fn z_variance(p: &[V3]) -> f32 {
        let m = p.iter().map(|v| v[2]).sum::<f32>() / p.len() as f32;
        p.iter().map(|v| (v[2] - m).powi(2)).sum::<f32>() / p.len() as f32
    }

    #[test]
    fn boundary_vertices_keep_only_boundary_neighbours() {
        let m = bumpy();
        let nb = neighbors(&m);
        assert_eq!((nb.boundary[0], nb.boundary[12]), (true, false));
        assert_eq!(nb.all[1].len(), 3);
        assert_eq!(nb.interior[1].len(), 2, "the edge to the inside is not a boundary edge");
        assert_eq!(nb.interior[12].len(), 4);
    }

    #[test]
    fn smoothing_filters_reduce_and_enhance_raises_the_height_variance() {
        let m = bumpy();
        let nb = neighbors(&m);
        let f = vec![0.5; m.verts.len()];
        let v0 = z_variance(&m.verts);
        assert!(z_variance(&smooth(&m.verts, &nb, &f)) < v0);
        assert!(z_variance(&relax(&m.verts, &m.faces, &nb, &f)) <= v0 + 1e-6);
        assert!(z_variance(&surface_smooth(&m.verts, &nb, &f, SURFACE_SMOOTH_SHAPE_PRESERVATION, SURFACE_SMOOTH_CURRENT_VERTEX)) < v0);
        assert!(z_variance(&enhance_details(&m.verts, &nb, &f)) > v0);
        /* Zero factor: nothing moves. */
        let z = vec![0.0; m.verts.len()];
        assert_eq!(smooth(&m.verts, &nb, &z), m.verts);
        assert_eq!(enhance_details(&m.verts, &nb, &z), m.verts);
    }

    #[test]
    fn relax_slides_vertices_along_the_surface() {
        /* A flat grid with the centre vertex pushed sideways: relax moves it back, staying in the plane. */
        let mut m = bumpy();
        for v in &mut m.verts {
            v[2] = 0.0;
        }
        m.verts[12][0] += 0.3;
        let nb = neighbors(&m);
        let r = relax(&m.verts, &m.faces, &nb, &vec![1.0; m.verts.len()]);
        assert!((r[12][0] - 2.0).abs() < 1e-5 && r[12][2].abs() < 1e-6, "{:?}", r[12]);
    }
}
