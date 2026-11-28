//! Port of `multires_reshape_smooth_object_grids_with_details()` (`multires_reshape_smooth.cc`):
//! reshaping at a level below the top level keeps the detail of the top level. For every top level point
//! the original detail (original top level position minus the subdivided original reshape level surface)
//! is written in the tangent frame of the subdivided original surface (`evaluate_higher_grid_positions_with_details`:
//! `original_detail_delta_tangent`) and added to the subdivided edited surface in the frame found there.
//! Blender takes the frames from the limit surface (du, dv, normal); this port builds an orthonormal frame
//! per vertex of the subdivided mesh (normal, first neighbour projected, their cross product), the same on
//! both surfaces because their topology is the same. Subdivision levels stand for the limit surface.

use crate::mesh::{add, cross, dot, normalized, scale, sub, Mesh, V3};

/// Orthonormal frame `[t1, t2, n]` of every vertex (the first neighbour along a face edge gives `t1`).
fn frames(m: &Mesh) -> Vec<[V3; 3]> {
    let normals = m.vertex_normals();
    let mut first: Vec<Option<u32>> = vec![None; m.verts.len()];
    for f in &m.faces {
        for i in 0..f.len() {
            first[f[i] as usize].get_or_insert(f[(i + 1) % f.len()]);
        }
    }
    (0..m.verts.len())
        .map(|v| {
            let n = normalized(normals[v]);
            let toward = first[v].map_or([1.0, 0.0, 0.0], |o| sub(m.verts[o as usize], m.verts[v]));
            let mut t1 = sub(toward, scale(n, dot(toward, n)));
            if dot(t1, t1) < 1e-12 {
                /* Neighbour along the normal or a lone vertex: any axis not parallel to `n`. */
                let axis = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
                t1 = sub(axis, scale(n, dot(axis, n)));
            }
            let t1 = normalized(t1);
            [t1, cross(n, t1), n]
        })
        .collect()
}

/// Positions at `top` of the edited reshape level: `new_r` are the wanted vertices of `base` subdivided
/// `reshape` times, `orig_r` and `orig_top` the original shape at the reshape and the top level (the same
/// vertex layouts). `None` on a level or size mismatch.
pub fn smooth_with_details(base: &Mesh, reshape: usize, top: usize, orig_r: &[V3], new_r: &[V3], orig_top: &[V3]) -> Option<Vec<V3>> {
    if reshape == 0 || reshape > top {
        return None;
    }
    let topology = base.subdivided(reshape as u32);
    if orig_r.len() != topology.verts.len() || new_r.len() != topology.verts.len() {
        return None;
    }
    let steps = (top - reshape) as u32;
    let orig_surface = Mesh { verts: orig_r.to_vec(), faces: topology.faces.clone() }.subdivided(steps);
    let new_surface = Mesh { verts: new_r.to_vec(), faces: topology.faces }.subdivided(steps);
    if orig_top.len() != orig_surface.verts.len() {
        return None;
    }
    let (fo, fn_) = (frames(&orig_surface), frames(&new_surface));
    Some(
        (0..orig_top.len())
            .map(|i| {
                let d = sub(orig_top[i], orig_surface.verts[i]);
                let local = [dot(d, fo[i][0]), dot(d, fo[i][1]), dot(d, fo[i][2])];
                let mut p = new_surface.verts[i];
                for k in 0..3 {
                    p = add(p, scale(fn_[i][k], local[k]));
                }
                p
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bumped() -> (Mesh, Vec<V3>) {
        let base = Mesh::grid(3, 3, 2.0);
        let mut top = base.subdivided(2).verts;
        for (i, v) in top.iter_mut().enumerate() {
            v[2] += 0.02 * ((i * 5 % 7) as f32 - 3.0);
        }
        (base, top)
    }

    #[test]
    fn unchanged_reshape_level_gives_back_the_original_top_level() {
        let (base, top) = bumped();
        let r = base.subdivided(1).verts;
        let got = smooth_with_details(&base, 1, 2, &r, &r, &top).unwrap();
        assert!(got.iter().zip(&top).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)));
    }

    #[test]
    fn moving_the_reshape_level_carries_the_detail_along() {
        let (base, top) = bumped();
        let r = base.subdivided(1).verts;
        let mut new_r = r.clone();
        for v in &mut new_r {
            v[2] += 1.0;
        }
        let got = smooth_with_details(&base, 1, 2, &r, &new_r, &top).unwrap();
        /* A flat lift by 1 of a plane: every point is the original one plus 1, detail kept (not flattened). */
        assert!(got.iter().zip(&top).all(|(a, b)| (a[2] - b[2] - 1.0).abs() < 1e-3 && (a[0] - b[0]).abs() < 1e-3));
        let smooth = Mesh { verts: new_r, faces: base.subdivided(1).faces }.subdivided(1).verts;
        assert!(got.iter().zip(&smooth).any(|(a, s)| (a[2] - s[2]).abs() > 0.01), "detail survives");
    }

    #[test]
    fn rejects_bad_levels_and_sizes() {
        let (base, top) = bumped();
        let r = base.subdivided(1).verts;
        assert!(smooth_with_details(&base, 0, 2, &r, &r, &top).is_none());
        assert!(smooth_with_details(&base, 3, 2, &r, &r, &top).is_none());
        assert!(smooth_with_details(&base, 1, 2, &r, &r[1..], &top).is_none());
    }
}
