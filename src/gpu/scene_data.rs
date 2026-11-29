//! Solid data of a whole scene in world space (`workbench_private.hh` role): every visible object's evaluated mesh,
//! moved by its world matrix, with the object id + 1 on each vertex.

use super::solid_mesh::{append, SolidData};
use crate::mesh::Mesh;
use crate::scene::{mat4_mul_point, Scene};

pub fn build(scene: &Scene) -> SolidData {
    let mut d = SolidData::default();
    for o in scene.objects.iter().filter(|o| !o.hidden) {
        let Some(mesh) = o.evaluated() else { continue };
        let m = o.world_matrix();
        let world = Mesh { verts: mesh.verts.iter().map(|&v| mat4_mul_point(&m, v)).collect(), faces: mesh.faces.clone() };
        append(&mut d, &world, o.id + 1);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(mut s: Scene) -> Scene {
        s.update_eval();
        s
    }

    #[test]
    fn the_startup_cube_is_world_space_with_its_id() {
        let s = lit(Scene::startup());
        let d = build(&s);
        let n = s.objects.iter().filter(|o| !o.hidden && o.evaluated().is_some()).count();
        assert!(n >= 1 && d.triangles() >= 12 * n.min(1));
        let first = s.objects.iter().find(|o| o.evaluated().is_some()).unwrap();
        assert!(d.vertices.iter().any(|v| v.id == first.id + 1));
        assert!(d.vertices.iter().all(|v| v.id >= 1));
    }

    #[test]
    fn hidden_objects_are_skipped_and_a_move_moves_the_vertices() {
        let mut s = lit(Scene::startup());
        let before = build(&s);
        let i = s.objects.iter().position(|o| o.evaluated().is_some() && !o.hidden).unwrap();
        s.objects[i].loc[0] += 5.0;
        let moved = build(&s);
        assert_eq!(moved.triangles(), before.triangles());
        let mx = |d: &SolidData| d.vertices.iter().filter(|v| v.id == s.objects[i].id + 1).map(|v| v.pos[0]).fold(f32::MIN, f32::max);
        assert!((mx(&moved) - mx(&before) - 5.0).abs() < 1e-4);
        s.objects[i].hidden = true;
        assert!(build(&s).vertices.iter().all(|v| v.id != s.objects[i].id + 1));
    }
}
