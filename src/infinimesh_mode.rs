//! Infinimesh Mode display mesh: the active mesh as quad patches, refined by Catmull-Clark until it holds at least
//! `min_quads` quads (`infinimesh::subdivision`), converted back to a plain `Mesh` for the workbench drawing.
//! Positions stay in object space (`build_patches` with `norm = false`).

use crate::infinimesh::subdivision::{build_patches, refine_mesh_to};
use crate::mesh::Mesh;
use glam::Vec3;

/// The refined mesh, or `None` for a mesh without geometry or a face that the patch builder rejects.
pub fn display_mesh(mesh: &Mesh, min_quads: usize) -> Option<Mesh> {
    let pos: Vec<Vec3> = mesh.verts.iter().map(|&[x, y, z]| Vec3::new(x, y, z)).collect();
    let patches = build_patches(pos, mesh.faces.clone(), false).ok()?;
    let refined = refine_mesh_to(patches, min_quads);
    Some(Mesh { verts: refined.pos.iter().map(|p| p.to_array()).collect(), faces: refined.quads.iter().map(|q| q.to_vec()).collect() })
}

/// Pixels one display quad should span on screen (the Infinimesh tile-error target, here for the CPU preview).
pub const TARGET_QUAD_PX: f32 = 8.0;
/// Frame time the governor holds (`Scene::govern_infinimesh`).
pub const TARGET_FRAME_MS: f32 = 8.0;
/// Fewest quads the display mesh is refined to.
pub const MIN_BUDGET: usize = 64;

/// Quads for an object that spans `screen_px` pixels: its screen area over the area of one target quad, rounded up
/// to a power of two so that small view changes do not change the refinement level, clamped to `MIN_BUDGET..=cap`.
/// `screen_px <= 0` (unknown) gives `cap`.
pub fn view_budget(screen_px: f32, target_quad_px: f32, cap: usize) -> usize {
    if !(screen_px > 0.0) || !(target_quad_px > 0.0) {
        return cap;
    }
    let quads = (screen_px / target_quad_px).powi(2).min(cap as f32).ceil() as usize;
    quads.max(1).next_power_of_two().clamp(MIN_BUDGET, cap.max(MIN_BUDGET))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_follows_the_screen_size_within_its_bounds() {
        assert_eq!(view_budget(0.0, 8.0, 4096), 4096, "unknown size");
        assert_eq!(view_budget(8.0, 8.0, 4096), MIN_BUDGET, "tiny");
        assert_eq!(view_budget(200.0, 8.0, 4096), 1024);
        assert_eq!(view_budget(2000.0, 8.0, 4096), 4096, "capped");
        assert!(view_budget(100.0, 8.0, 65536) < view_budget(400.0, 8.0, 65536));
    }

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
