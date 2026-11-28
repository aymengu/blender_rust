//! Multires modifier evaluation from displacement grids.
//!
//! Modelled on Blender `MOD_multires.cc` (`modify_mesh()`: subdivide the base to `multires_get_level()`) and
//! `subdiv_displacement_multires.cc` (grids sampled at the evaluated level; a coarser level reads every
//! `skip`-th point of the stored grid, as `multires_copy_grid()` does).
//! Grids here hold the object-space *delta* from plain subdivision, so zero grids give plain subdivision and
//! a level below the stored top level gives the coarse displaced surface. Optimal Display edge flags are
//! not ported.

use crate::mesh::Mesh;
use crate::multires_mdisps::{MDisps, SIDE_TOT};
use crate::multires_reshape_vertcos::{grids_from_vertcos, vertcos_from_grids};

/// Stores sculpted positions of `base` at `level` as delta grids (`None` on a size mismatch or level 0).
pub fn deltas_from_vertcos(base: &Mesh, level: usize, positions: &[[f32; 3]]) -> Option<Vec<MDisps>> {
    let plain = base.subdivided(level as u32);
    let mut grids = grids_from_vertcos(base, level, positions)?;
    let plain_grids = grids_from_vertcos(base, level, &plain.verts)?;
    for (g, p) in grids.iter_mut().zip(&plain_grids) {
        for (d, q) in g.disps.iter_mut().zip(&p.disps) {
            *d = [d[0] - q[0], d[1] - q[1], d[2] - q[2]];
        }
    }
    Some(grids)
}

/// Mesh at `level` (clamped to the stored top level of `deltas`; level 0 is the base mesh).
pub fn evaluate(base: &Mesh, deltas: &[MDisps], level: usize) -> Mesh {
    let top = deltas.first().map_or(0, |g| g.level());
    let level = level.min(top);
    let mut mesh = base.subdivided(level as u32);
    if level == 0 {
        return mesh;
    }
    let (size_a, size_b) = (SIDE_TOT[level], SIDE_TOT[top]);
    let coarse: Vec<MDisps> = deltas
        .iter()
        .map(|g| {
            let mut c = MDisps::new(level);
            c.copy_grid(g, size_a, size_b);
            c
        })
        .collect();
    if let Some(d) = vertcos_from_grids(base, level, &coarse) {
        // `vertcos_from_grids` starts from the plain mesh and overwrites every vertex with its grid value.
        for (v, d) in mesh.verts.iter_mut().zip(d) {
            *v = [v[0] + d[0], v[1] + d[1], v[2] + d[2]];
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_deltas(base: &Mesh, level: usize) -> Vec<MDisps> {
        let n: usize = base.faces.iter().map(|f| f.len()).sum();
        vec![MDisps::new(level); n]
    }

    #[test]
    fn zero_grids_equal_plain_subdivision() {
        let cube = Mesh::cube(2.0);
        let m = evaluate(&cube, &zero_deltas(&cube, 2), 2);
        assert_eq!(m.verts, cube.subdivided(2).verts);
        assert_eq!(evaluate(&cube, &zero_deltas(&cube, 2), 0).verts, cube.verts);
    }

    #[test]
    fn stored_level_reproduces_sculpt_and_lower_level_gets_coarse_surface() {
        let cube = Mesh::cube(2.0);
        let mut pos = cube.subdivided(2).verts;
        let d = [0.5, -0.25, 1.0];
        pos[0] = [pos[0][0] + d[0], pos[0][1] + d[1], pos[0][2] + d[2]];
        let deltas = deltas_from_vertcos(&cube, 2, &pos).unwrap();
        assert_eq!(evaluate(&cube, &deltas, 2).verts, pos);
        let l1 = evaluate(&cube, &deltas, 1);
        let plain1 = cube.subdivided(1);
        let want = [plain1.verts[0][0] + d[0], plain1.verts[0][1] + d[1], plain1.verts[0][2] + d[2]];
        assert_eq!(l1.verts[0], want);
        assert_eq!(l1.verts[5], plain1.verts[5]);
        assert_eq!(l1.faces.len(), plain1.faces.len());
    }

    #[test]
    fn level_above_stored_is_clamped() {
        let cube = Mesh::cube(2.0);
        let m = evaluate(&cube, &zero_deltas(&cube, 1), 5);
        assert_eq!(m.verts.len(), cube.subdivided(1).verts.len());
    }
}
