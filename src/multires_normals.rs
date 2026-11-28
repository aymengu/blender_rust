//! Incremental vertex normals of an evaluated Multires level (`subdiv_ccg.cc`: `BKE_subdiv_ccg_update_normals`
//! recomputes the normals of the touched grid faces only, `subdiv_ccg_average_grids_boundaries` shares them over
//! grid boundaries). The cache keeps the area weighted smooth normals of `Mesh::vertex_normals` for the plain
//! quads of the level and, after a stroke moved some vertices, recomputes only the vertices that share a quad
//! with a moved one. Faces are summed in index order, so the result equals a full recomputation exactly.

use crate::mesh::{normalized, Mesh};

type V3 = [f32; 3];

#[derive(Clone)]
pub struct NormalCache {
    /// CSR: the quads around every vertex, ascending.
    start: Vec<u32>,
    quads: Vec<u32>,
    pub normals: Vec<V3>,
}

fn area_normal(m: &Mesh, f: usize) -> V3 {
    m.face_area_normal(f)
}

impl NormalCache {
    /// Builds the incidence table and all normals of `m`.
    pub fn new(m: &Mesh) -> NormalCache {
        let mut count = vec![0u32; m.verts.len() + 1];
        for f in &m.faces {
            for &v in f {
                count[v as usize + 1] += 1;
            }
        }
        for i in 0..m.verts.len() {
            count[i + 1] += count[i];
        }
        let mut fill = count.clone();
        let mut quads = vec![0u32; *count.last().unwrap() as usize];
        for (qi, f) in m.faces.iter().enumerate() {
            for &v in f {
                quads[fill[v as usize] as usize] = qi as u32;
                fill[v as usize] += 1;
            }
        }
        let mut c = NormalCache { start: count, quads, normals: vec![[0.0; 3]; m.verts.len()] };
        let all: Vec<usize> = (0..m.verts.len()).collect();
        c.recompute(m, &all);
        c
    }

    fn recompute(&mut self, m: &Mesh, verts: &[usize]) {
        for &v in verts {
            let mut n = [0.0f32; 3];
            for &q in &self.quads[self.start[v] as usize..self.start[v + 1] as usize] {
                let a = area_normal(m, q as usize);
                n = [n[0] + a[0], n[1] + a[1], n[2] + a[2]];
            }
            self.normals[v] = normalized(n);
        }
    }

    /// After the vertices `moved` changed in `m`: recomputes the normals of the vertices of every quad that holds one
    /// of them. Returns how many normals were recomputed.
    pub fn update(&mut self, m: &Mesh, moved: &[usize]) -> usize {
        let mut quads: Vec<u32> = moved.iter().flat_map(|&v| self.quads[self.start[v] as usize..self.start[v + 1] as usize].iter().copied()).collect();
        quads.sort_unstable();
        quads.dedup();
        let mut verts: Vec<usize> = quads.iter().flat_map(|&q| m.faces[q as usize].iter().map(|&v| v as usize)).collect();
        verts.sort_unstable();
        verts.dedup();
        self.recompute(m, &verts);
        verts.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_update_equals_full_recomputation_and_touches_few_vertices() {
        let mut m = Mesh::grid(8, 8, 2.0).subdivided(2);
        let mut c = NormalCache::new(&m);
        assert_eq!(c.normals, m.vertex_normals());
        let moved = [40usize, 41, 57];
        for &v in &moved {
            m.verts[v][2] += 0.3;
        }
        let n = c.update(&m, &moved);
        assert_eq!(c.normals, m.vertex_normals());
        assert!(n > 0 && n < m.verts.len() / 4, "{n} of {}", m.verts.len());
        assert_eq!(c.update(&m, &[]), 0);
    }
}
