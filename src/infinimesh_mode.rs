//! Infinimesh Mode display mesh: the active mesh as quad patches, refined by Catmull-Clark until it holds at least
//! `min_quads` quads (`infinimesh::subdivision`), converted back to a plain `Mesh` for the workbench drawing.
//! Positions stay in object space (`build_mesh_ex` with `norm = false`).

use crate::infinimesh::subdivision::{build_mesh_ex, refine_mesh_to};
use crate::mesh::Mesh;
use glam::Vec3;

/// The refined mesh, or `None` for a mesh without geometry or a face that the patch builder rejects.
pub fn display_mesh(mesh: &Mesh, min_quads: usize) -> Option<Mesh> {
    let pos: Vec<Vec3> = mesh.verts.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect();
    let patches = build_mesh_ex(pos, mesh.faces.clone(), false).ok()?;
    let refined = refine_mesh_to(patches, min_quads);
    Some(Mesh { verts: refined.pos.iter().map(|p| p.to_array()).collect(), faces: refined.quads.iter().map(|q| q.to_vec()).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_is_refined_to_at_least_the_quad_budget() {
        let m = display_mesh(&Mesh::cube(2.0), 100).expect("cube");
        assert!(m.faces.len() >= 100 && m.faces.iter().all(|f| f.len() == 4));
        assert!(m.faces.iter().flatten().all(|&i| (i as usize) < m.verts.len()));
    }

    #[test]
    fn refinement_keeps_the_centroid_and_shrinks_into_the_cage() {
        let cube = Mesh::cube(2.0);
        let m = display_mesh(&cube, 96).unwrap();
        let n = m.verts.len() as f32;
        let c: Vec<f32> = (0..3).map(|k| m.verts.iter().map(|v| v[k]).sum::<f32>() / n).collect();
        assert!(c.iter().all(|x| x.abs() < 1e-3), "{c:?}");
        assert!(m.verts.iter().all(|v| v.iter().all(|x| x.abs() <= 1.0 + 1e-4)));
    }

    #[test]
    fn a_mesh_without_geometry_gives_none() {
        assert!(display_mesh(&Mesh { verts: vec![], faces: vec![] }, 10).is_none());
    }
}
