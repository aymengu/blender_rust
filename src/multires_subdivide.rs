//! Multires Subdivide keeping displacements (Linear mode).
//!
//! Modelled on Blender `multires_reshape_subdivide.cc`:
//!  - `multires_subdivide_create_object_space_linear_grids()`: level-1 grids from face centre, edge midpoints
//!    and the corner vertex (`disps[0..4]`, `totdisp = 4`)
//!  - `multires_subdivide_create_tangent_displacement_linear_grids()`: a new top level upsamples the existing
//!    grids; the Linear mode keeps every existing point exactly. The tangent-space conversion of the reshape
//!    context is not ported: grids here stay in object space.

use crate::mesh::Mesh;
use crate::multires_mdisps::{MDisps, SIDE_TOT};

fn mid(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5]
}

/// `multires_subdivide_create_object_space_linear_grids()`: one level-1 grid per face corner, in corner order.
pub fn create_object_space_linear_grids(mesh: &Mesh) -> Vec<MDisps> {
    let mut out = Vec::new();
    for face in &mesh.faces {
        let n = face.len();
        let mut center = [0.0f32; 3];
        for &v in face {
            let p = mesh.verts[v as usize];
            center = [center[0] + p[0], center[1] + p[1], center[2] + p[2]];
        }
        center = [center[0] / n as f32, center[1] / n as f32, center[2] / n as f32];
        for l in 0..n {
            let vert = mesh.verts[face[l] as usize];
            let next = mesh.verts[face[(l + 1) % n] as usize];
            let prev = mesh.verts[face[(l + n - 1) % n] as usize];
            out.push(MDisps { totdisp: 4, disps: vec![center, mid(vert, next), mid(vert, prev), vert] });
        }
    }
    out
}

/// Upsamples one grid by a level (side `s` -> `2s - 1`): existing points keep their place on the even lattice,
/// new points are the linear mean of their neighbours, so Linear subdivide preserves every displacement.
pub fn upsample_grid(grid: &MDisps) -> MDisps {
    let lvl = grid.level();
    let s = SIDE_TOT[lvl];
    let t = 2 * s - 1;
    let mut out = MDisps { totdisp: t * t, disps: vec![[0.0; 3]; t * t] };
    let at = |x: usize, y: usize| grid.disps[y * s + x];
    for y in 0..t {
        for x in 0..t {
            let (x0, y0) = (x / 2, y / 2);
            let (x1, y1) = ((x + 1) / 2, (y + 1) / 2);
            let a = mid(at(x0, y0), at(x1, y0));
            let b = mid(at(x0, y1), at(x1, y1));
            out.disps[y * t + x] = mid(a, b);
        }
    }
    out
}

/// Subdivide: level 0 creates the linear grids of the base mesh, higher levels upsample the stored grids.
pub fn subdivide_grids(mesh: &Mesh, layer: &mut Vec<MDisps>, totlvl: usize) {
    if totlvl == 0 || layer.is_empty() {
        *layer = create_object_space_linear_grids(mesh);
    } else {
        for g in layer.iter_mut() {
            *g = upsample_grid(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_one_grids_follow_blender_layout() {
        let cube = Mesh::cube(2.0);
        let g = create_object_space_linear_grids(&cube);
        assert_eq!(g.len(), 24);
        assert!(g.iter().all(|m| m.totdisp == 4 && m.disps.len() == 4));
        let f0 = &cube.faces[0];
        let v = cube.verts[f0[0] as usize];
        assert_eq!(g[0].disps[3], v);
        assert_eq!(g[0].disps[1], mid(v, cube.verts[f0[1] as usize]));
        assert_eq!(g[0].disps[2], mid(v, cube.verts[f0[3] as usize]));
    }

    #[test]
    fn upsample_preserves_displaced_points_exactly() {
        let cube = Mesh::cube(2.0);
        let mut layer = Vec::new();
        subdivide_grids(&cube, &mut layer, 0);
        layer[0].disps[3] = [9.0, -2.5, 4.0]; // "sculpted" corner point
        layer[0].disps[0] = [1.0, 1.0, 7.0];
        subdivide_grids(&cube, &mut layer, 1);
        let g = &layer[0];
        assert_eq!((g.level(), g.disps.len()), (2, 9));
        assert_eq!(g.disps[8], [9.0, -2.5, 4.0]); // (2,2) holds old (1,1)
        assert_eq!(g.disps[0], [1.0, 1.0, 7.0]);
        subdivide_grids(&cube, &mut layer, 2);
        assert_eq!(layer[0].disps[24], [9.0, -2.5, 4.0]);
        assert_eq!(layer[0].disps[0], [1.0, 1.0, 7.0]);
    }

    #[test]
    fn new_points_are_midpoints() {
        let cube = Mesh::cube(2.0);
        let mut layer = create_object_space_linear_grids(&cube);
        layer[0].disps[1] = [4.0, 0.0, 0.0];
        layer[0].disps[0] = [0.0, 0.0, 0.0];
        let up = upsample_grid(&layer[0]);
        assert_eq!(up.disps[1], mid(layer[0].disps[0], layer[0].disps[1]));
    }
}
