//! Reshape displacement grids from subdivided vertex positions (and the inverse read-back).
//!
//! Modelled on Blender `multires_reshape_vertcos.cc` (`multires_reshape_assign_final_coords_from_vertcos()`):
//! every grid point at the reshape level takes the coordinate of its subdivision vertex; points on a grid
//! boundary are shared by neighbouring grids and so are assigned from the same vertex. Blender finds the
//! vertex through its subdiv mesh layout and ptex coords; this port uses the layout of `Mesh::subdivided`,
//! where quad `4q + i` is corner `i` of quad `q` and has the vertices `[corner, next edge, centre, prev edge]`.
//! Grids are in object space (see `multires_subdivide.rs`).

use crate::mesh::Mesh;
use crate::multires_mdisps::{MDisps, SIDE_TOT};

/// Grid coordinates `(x, y)` of the four vertices of every quad of one corner grid at `level`, in the order of
/// the subdivided mesh's quads. Level 1 is the single quad `[vertex (1,1), next edge (1,0), centre (0,0),
/// prev edge (0,1)]` of Blender's linear grids; each further level splits a quad like Catmull-Clark.
pub(crate) fn quad_template(level: usize) -> Vec<[[usize; 2]; 4]> {
    let mut quads = vec![[[1, 1], [1, 0], [0, 0], [0, 1]]];
    for _ in 1..level {
        let mut next = Vec::with_capacity(quads.len() * 4);
        for q in &quads {
            let p: Vec<[usize; 2]> = q.iter().map(|c| [c[0] * 2, c[1] * 2]).collect();
            let mid = |a: [usize; 2], b: [usize; 2]| [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
            let center = mid(mid(p[0], p[1]), mid(p[2], p[3]));
            for i in 0..4 {
                next.push([p[i], mid(p[i], p[(i + 1) % 4]), center, mid(p[(i + 3) % 4], p[i])]);
            }
        }
        quads = next;
    }
    quads
}

/// Vertex count of `base` subdivided `level` times is `evaluated.verts.len()`; `positions` must match it.
/// Returns the grids (one per base corner) at `level`, or `None` on a size mismatch or `level == 0`.
pub fn grids_from_vertcos(base: &Mesh, level: usize, positions: &[[f32; 3]]) -> Option<Vec<MDisps>> {
    if level == 0 || level > 13 {
        return None;
    }
    let side = SIDE_TOT[level];
    let template = quad_template(level);
    let corners: usize = base.faces.iter().map(|f| f.len()).sum();
    let leaf_faces = corners * template.len();
    let evaluated = base.subdivided(level as u32);
    if positions.len() != evaluated.verts.len() || evaluated.faces.len() != leaf_faces {
        return None;
    }
    let mut grids = vec![MDisps { totdisp: side * side, disps: vec![[0.0; 3]; side * side] }; corners];
    for (c, grid) in grids.iter_mut().enumerate() {
        for (k, q) in template.iter().enumerate() {
            let face = &evaluated.faces[c * template.len() + k];
            for (i, xy) in q.iter().enumerate() {
                grid.disps[xy[1] * side + xy[0]] = positions[face[i] as usize];
            }
        }
    }
    Some(grids)
}

/// Inverse of `grids_from_vertcos()`: the vertex positions of the mesh at `level` read from the grids.
pub fn vertcos_from_grids(base: &Mesh, level: usize, grids: &[MDisps]) -> Option<Vec<[f32; 3]>> {
    if level == 0 || level > 13 {
        return None;
    }
    let side = SIDE_TOT[level];
    let template = quad_template(level);
    let evaluated = base.subdivided(level as u32);
    let corners: usize = base.faces.iter().map(|f| f.len()).sum();
    if grids.len() != corners || grids.iter().any(|g| g.disps.len() != side * side) {
        return None;
    }
    let mut out = evaluated.verts.clone();
    for (c, grid) in grids.iter().enumerate() {
        for (k, q) in template.iter().enumerate() {
            let face = &evaluated.faces[c * template.len() + k];
            for (i, xy) in q.iter().enumerate() {
                out[face[i] as usize] = grid.disps[xy[1] * side + xy[0]];
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_covers_every_grid_point() {
        for level in 1..=4 {
            let side = SIDE_TOT[level];
            let mut seen = vec![false; side * side];
            for q in quad_template(level) {
                for xy in q {
                    seen[xy[1] * side + xy[0]] = true;
                }
            }
            assert!(seen.iter().all(|&s| s), "level {level}");
        }
    }

    #[test]
    fn moved_vertex_at_level_two_is_reproduced_and_base_unchanged() {
        let cube = Mesh::cube(2.0);
        let base_before = cube.verts.clone();
        let mut pos = cube.subdivided(2).verts;
        pos[40] = [pos[40][0] + 0.7, pos[40][1] - 0.3, pos[40][2] + 1.1];
        let grids = grids_from_vertcos(&cube, 2, &pos).unwrap();
        let back = vertcos_from_grids(&cube, 2, &grids).unwrap();
        assert_eq!(back, pos);
        assert_eq!(cube.verts, base_before);
    }

    #[test]
    fn shared_boundary_points_agree_between_grids() {
        let cube = Mesh::cube(2.0);
        let pos = cube.subdivided(1).verts;
        let g = grids_from_vertcos(&cube, 1, &pos).unwrap();
        let verts_at_corner: Vec<[f32; 3]> = g.iter().map(|m| m.disps[3]).collect();
        for (c, face_corner) in cube.faces.iter().flatten().enumerate() {
            assert_eq!(verts_at_corner[c], pos[*face_corner as usize]);
        }
    }

    #[test]
    fn size_mismatch_and_level_zero_are_rejected() {
        let cube = Mesh::cube(2.0);
        assert!(grids_from_vertcos(&cube, 2, &[[0.0; 3]; 3]).is_none());
        assert!(grids_from_vertcos(&cube, 0, &cube.verts).is_none());
    }
}
