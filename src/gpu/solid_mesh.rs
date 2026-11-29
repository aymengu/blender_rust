//! Vertex and index data of a `Mesh` for the GPU solid pass (`gpu_vertex_buffer.cc` role): every face is fanned into
//! triangles with flat normals, so each triangle owns its three vertices and the indices count up.

use crate::mesh::Mesh;
use glam::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SolidVertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    /// Object id + 1 (0 = background) for the picking target.
    pub id: u32,
}

#[derive(Debug, Default, PartialEq)]
pub struct SolidData {
    pub vertices: Vec<SolidVertex>,
    pub indices: Vec<u32>,
}

impl SolidData {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// Fan-triangulates `mesh`; faces with fewer than 3 corners or an index outside `verts` are skipped. The flat normal
/// of a triangle is its normalised winding normal (`+Z` for a degenerate one).
pub fn build(mesh: &Mesh) -> SolidData {
    let mut d = SolidData::default();
    append(&mut d, mesh, 0);
    d
}

/// Appends the triangles of `mesh` to `d`, every vertex carrying `id`.
pub fn append(d: &mut SolidData, mesh: &Mesh, id: u32) {
    for f in &mesh.faces {
        if f.len() < 3 || f.iter().any(|&i| i as usize >= mesh.verts.len()) {
            continue;
        }
        let p = |k: usize| Vec3::from_array(mesh.verts[f[k] as usize]);
        for k in 1..f.len() - 1 {
            let (a, b, c) = (p(0), p(k), p(k + 1));
            let n = (b - a).cross(c - a).try_normalize().unwrap_or(Vec3::Z);
            for q in [a, b, c] {
                d.indices.push(d.vertices.len() as u32);
                d.vertices.push(SolidVertex { pos: q.to_array(), nrm: n.to_array(), id });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_has_twelve_triangles_with_outward_unit_normals() {
        let d = build(&Mesh::cube(2.0));
        assert_eq!((d.triangles(), d.indices.len(), d.vertices.len()), (12, 36, 36));
        for t in d.vertices.chunks(3) {
            let c = t.iter().map(|v| Vec3::from_array(v.pos)).sum::<Vec3>() / 3.0;
            let n = Vec3::from_array(t[0].nrm);
            assert!((n.length() - 1.0).abs() < 1e-5);
            assert!(n.dot(c) > 0.0, "outward: {n:?} at {c:?}");
        }
        assert_eq!(bytemuck::cast_slice::<SolidVertex, u8>(&d.vertices).len(), 36 * 28);
    }

    #[test]
    fn an_ngon_fans_and_bad_faces_are_skipped() {
        let m = Mesh {
            verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 1.0, 0.0]],
            faces: vec![vec![0, 1, 2, 3, 4], vec![0, 1], vec![0, 1, 9]],
        };
        let d = build(&m);
        assert_eq!(d.triangles(), 3);
        assert!(d.vertices.iter().all(|v| v.nrm == [0.0, 0.0, 1.0]));
        assert_eq!(build(&Mesh { verts: vec![], faces: vec![] }), SolidData::default());
    }
}
