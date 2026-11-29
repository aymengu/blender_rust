//! Per mesh batch cache with a dirty flag, after `MeshBatchCache` in `draw_cache_impl_mesh.cc`:
//! `DRW_mesh_batch_cache_dirty_tag(BKE_MESH_BATCH_DIRTY_ALL)` sets `is_dirty`, and the next
//! validate (`mesh_batch_cache_init`) drops every buffer and clears the flag. The triangulated
//! corner tris and the vertex normals are kept until then, so a redraw costs no mesh walk.

#![allow(dead_code)]

use crate::mesh::Mesh;
use std::sync::Arc;

type V3 = [f32; 3];

#[derive(Default)]
pub struct MeshBatchCache {
    is_dirty: bool,
    tris: Option<Arc<Vec<(u32, [u32; 3])>>>,
    normals: Option<Arc<Vec<V3>>>,
}

impl MeshBatchCache {
    /// `BKE_MESH_BATCH_DIRTY_ALL`.
    pub fn dirty_tag(&mut self) {
        self.is_dirty = true;
    }

    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    /// `mesh_batch_cache_valid` + `mesh_batch_cache_init`: a dirty cache is reset.
    fn validate(&mut self) {
        if self.is_dirty {
            *self = Self::default();
        }
    }

    /// Triangle fans (face, corners), built once per revision.
    pub fn tris(&mut self, mesh: &Mesh) -> Arc<Vec<(u32, [u32; 3])>> {
        self.validate();
        self.tris.get_or_insert_with(|| Arc::new(mesh.triangles())).clone()
    }

    /// Vertex normals, built once per revision.
    pub fn normals(&mut self, mesh: &Mesh) -> Arc<Vec<V3>> {
        self.validate();
        self.normals.get_or_insert_with(|| Arc::new(mesh.vertex_normals())).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_get_is_cached() {
        let mut c = MeshBatchCache::default();
        let m = Mesh::plane(2.0);
        assert!(Arc::ptr_eq(&c.tris(&m), &c.tris(&m)));
        assert!(Arc::ptr_eq(&c.normals(&m), &c.normals(&m)));
        assert_eq!(c.tris(&m).len(), 2);
    }

    #[test]
    fn dirty_tag_invalidates_once() {
        let mut c = MeshBatchCache::default();
        let mut m = Mesh::plane(2.0);
        let a = c.tris(&m);
        let n = c.normals(&m);
        m.faces[0].reverse();
        assert!(Arc::ptr_eq(&a, &c.tris(&m)), "no tag, no rebuild");
        c.dirty_tag();
        assert!(c.is_dirty());
        let b = c.tris(&m);
        assert!(!Arc::ptr_eq(&a, &b) && !c.is_dirty());
        assert!(!Arc::ptr_eq(&n, &c.normals(&m)), "all buffers are dropped");
        assert!(Arc::ptr_eq(&b, &c.tris(&m)));
    }
}
