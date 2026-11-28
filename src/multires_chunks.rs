//! Chunked, parallel multires evaluation (beyond Blender: it is meant for multi-million polygon levels).
//!
//! Blender writes each grid on its own task (`multires_reshape_assign_final_coords_from_ccg()`,
//! multires_reshape_ccg.cc, `threading::parallel_for` over the grids with a work-balanced grain size, since "each
//! grid writes to its own displacement grid, so there are no write conflicts") and keeps the evaluated level in
//! `SubdivCCG` (multires_subdiv.cc). Here the base faces are split into chunks of `chunk_faces`; the plain
//! subdivision of the level is kept once, and a chunk is re-evaluated as `plain + delta` for the corner grids
//! of its faces only, so a stroke recomputes just the chunks it touched. Chunks run on scoped threads and the
//! results are applied in chunk order, so the outcome is deterministic and equals `multires_evaluate::evaluate`.

use crate::mesh::Mesh;
use std::borrow::Cow;
use crate::multires_mdisps::{MDisps, SIDE_TOT};
use crate::multires_reshape_vertcos::quad_template;

#[derive(Clone)]
pub struct ChunkedEval {
    level: usize,
    chunk_faces: usize,
    plain: Mesh,
    /// First corner (grid index) of every base face, and one past the last.
    corner_start: Vec<usize>,
    template: Vec<[[usize; 2]; 4]>,
    /// The evaluated vertex positions at `level`.
    pub verts: Vec<[f32; 3]>,
}

impl ChunkedEval {
    /// Plain subdivision of `base` at `level` (>= 1) and chunks of `chunk_faces` base faces (>= 1).
    pub fn new(base: &Mesh, level: usize, chunk_faces: usize) -> ChunkedEval {
        let plain = base.subdivided(level as u32);
        let mut corner_start = Vec::with_capacity(base.faces.len() + 1);
        let mut c = 0;
        for f in &base.faces {
            corner_start.push(c);
            c += f.len();
        }
        corner_start.push(c);
        let verts = plain.verts.clone();
        ChunkedEval { level, chunk_faces: chunk_faces.max(1), plain, corner_start, template: quad_template(level), verts }
    }

    /// Level evaluated.
    pub fn level(&self) -> usize {
        self.level
    }

    /// The plain subdivision the chunks add the deltas to.
    pub fn plain(&self) -> &Mesh {
        &self.plain
    }

    /// Leaf quads per corner grid (`quad_template`).
    pub fn quads_per_corner(&self) -> usize {
        self.template.len()
    }

    /// Grid index range of the corners of base face `face`.
    pub fn corners_of_face(&self, face: usize) -> std::ops::Range<usize> {
        self.corner_start[face]..self.corner_start[face + 1]
    }

    /// Grid point `[x, y]` of the leaf quad vertices of quad `k` (see `quad_template`).
    pub fn template_quad(&self, k: usize) -> [[usize; 2]; 4] {
        self.template[k]
    }

    pub fn chunk_count(&self) -> usize {
        (self.corner_start.len() - 1).div_ceil(self.chunk_faces)
    }

    /// Base face that owns grid `corner`.
    pub fn face_of_corner(&self, corner: usize) -> usize {
        self.corner_start.partition_point(|&s| s <= corner) - 1
    }

    /// Chunk holding base face `face`.
    pub fn chunk_of_face(&self, face: usize) -> usize {
        face / self.chunk_faces
    }

    /// Sorted unique chunks touched by the given base faces (a stroke's faces).
    pub fn chunks_for_faces(&self, faces: &[usize]) -> Vec<usize> {
        let mut c: Vec<usize> = faces.iter().map(|&f| self.chunk_of_face(f)).collect();
        c.sort_unstable();
        c.dedup();
        c
    }

    /// New values of every vertex of one chunk: `plain + delta` read at this level from `deltas` (grids of the
    /// stored top level; a lower level reads every `skip`-th point as `multires_copy_grid()` does).
    fn eval_chunk<'a>(&self, top: usize, grid_of: &(dyn Fn(usize) -> Cow<'a, MDisps> + Sync), chunk: usize) -> Vec<(u32, [f32; 3])> {
        let faces = self.corner_start.len() - 1;
        let (f0, f1) = (chunk * self.chunk_faces, ((chunk + 1) * self.chunk_faces).min(faces));
        let side = SIDE_TOT[self.level];
        let mut out = Vec::with_capacity((self.corner_start[f1] - self.corner_start[f0]) * self.template.len() * 4);
        let mut coarse = MDisps::new(self.level);
        for c in self.corner_start[f0]..self.corner_start[f1] {
            let full = grid_of(c);
            let grid: &MDisps = if top == self.level {
                &full
            } else {
                coarse.copy_grid(&full, side, SIDE_TOT[top]);
                &coarse
            };
            for (k, q) in self.template.iter().enumerate() {
                let face = &self.plain.faces[c * self.template.len() + k];
                for (i, xy) in q.iter().enumerate() {
                    let (p, d) = (self.plain.verts[face[i] as usize], grid.disps[xy[1] * side + xy[0]]);
                    out.push((face[i], [p[0] + d[0], p[1] + d[1], p[2] + d[2]]));
                }
            }
        }
        out
    }

    /// Re-evaluates the given chunks in parallel; returns the number of vertex writes made.
    pub fn update_chunks(&mut self, deltas: &[MDisps], chunks: &[usize]) -> usize {
        let top = deltas.first().map_or(0, |g| g.level());
        self.update_chunks_by(top, &|c| Cow::Borrowed(&deltas[c]), chunks)
    }

    /// `update_chunks` with the grid of each corner produced on demand (layers sum only the touched corners).
    pub fn update_chunks_by<'a>(&mut self, top: usize, grid_of: &(dyn Fn(usize) -> Cow<'a, MDisps> + Sync), chunks: &[usize]) -> usize {
        if chunks.is_empty() || top < self.level {
            return 0;
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(chunks.len());
        let per = chunks.len().div_ceil(threads);
        let this = &*self;
        let results: Vec<Vec<(u32, [f32; 3])>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunks
                .chunks(per)
                .map(|part| s.spawn(move || part.iter().map(|&c| this.eval_chunk(top, grid_of, c)).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let mut writes = 0;
        for r in results {
            writes += r.len();
            for (v, p) in r {
                self.verts[v as usize] = p;
            }
        }
        writes
    }

    /// Re-evaluates every chunk.
    pub fn update_all(&mut self, deltas: &[MDisps]) -> usize {
        let all: Vec<usize> = (0..self.chunk_count()).collect();
        self.update_chunks(deltas, &all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multires_evaluate::{deltas_from_vertcos, evaluate};

    fn sculpted(base: &Mesh, level: usize) -> Vec<MDisps> {
        let mut pos = base.subdivided(level as u32).verts;
        for (i, p) in pos.iter_mut().enumerate() {
            p[2] += (i % 7) as f32 * 0.01;
        }
        deltas_from_vertcos(base, level, &pos).unwrap()
    }

    #[test]
    fn parallel_chunked_evaluation_equals_full_evaluation() {
        let base = Mesh::cube(2.0).subdivided(2); // 96 faces
        let deltas = sculpted(&base, 2);
        for chunk in [1, 7, 32, 1000] {
            let mut ev = ChunkedEval::new(&base, 2, chunk);
            ev.update_all(&deltas);
            assert_eq!(ev.verts, evaluate(&base, &deltas, 2).verts, "chunk {chunk}");
        }
    }

    #[test]
    fn touching_one_chunk_updates_only_that_chunk() {
        let base = Mesh::cube(2.0);
        let mut deltas = sculpted(&base, 2);
        let mut ev = ChunkedEval::new(&base, 2, 2); // 3 chunks of 2 faces
        ev.update_all(&deltas);
        let before = ev.verts.clone();
        for g in &mut deltas[0..4] {
            g.disps[0] = [0.3, 0.4, 0.5]; // face centre of face 0 (shared by its 4 grids): only chunk 0 sees it
        }
        let touched = ev.chunks_for_faces(&[0]);
        assert_eq!(touched, [0]);
        let writes = ev.update_chunks(&deltas, &touched);
        assert_eq!(writes, 2 * 4 * 4 * 4); // 2 faces * 4 corners * 4 quads (level 2) * 4 verts
        assert_eq!(ev.verts, evaluate(&base, &deltas, 2).verts);
        let changed: Vec<_> = (0..before.len()).filter(|&i| before[i] != ev.verts[i]).collect();
        assert_eq!(changed.len(), 1);
    }

    #[test]
    fn lower_level_reads_the_coarse_surface() {
        let base = Mesh::cube(2.0);
        let deltas = sculpted(&base, 3);
        let mut ev = ChunkedEval::new(&base, 1, 4);
        ev.update_all(&deltas);
        assert_eq!(ev.verts, evaluate(&base, &deltas, 1).verts);
    }

    #[test]
    fn chunk_bookkeeping() {
        let ev = ChunkedEval::new(&Mesh::cube(2.0), 1, 4);
        assert_eq!((ev.chunk_count(), ev.chunk_of_face(3), ev.chunk_of_face(4)), (2, 0, 1));
        assert_eq!(ev.chunks_for_faces(&[5, 0, 4, 1]), [0, 1]);
    }
}
