//! Sculpting on a Multires object (`SubdivCCG` role, `subdiv_ccg.cc`; `multires_subdiv.cc`): the brush runs on
//! the evaluated mesh of the stored top level, and the vertices it moved are written into the grids of the active
//! layer by `multires_stroke::stroke`, which re-evaluates only the chunks of the touched base faces. The session
//! keeps the evaluated level (`ChunkedEval`), the shared-point table (`Sharing`) and a shadow copy of the
//! positions, so a dab costs the brush work plus a position compare, not a re-evaluation of the whole mesh.

use crate::mesh::Mesh;
use crate::multires_chunks::ChunkedEval;
use crate::multires_layers::LayerStack;
use crate::multires_sculpt_undo::{affected_corners, StrokeUndo};
use crate::multires_stroke::{stroke, Sharing, Touched};
use crate::sculpt::{self, Brush};

#[derive(Clone)]
pub struct MultiresSculpt {
    eval: ChunkedEval,
    sharing: Sharing,
    mesh: Mesh,
    mask: Vec<f32>,
    adj: sculpt::Topo,
    shadow: Vec<[f32; 3]>,
    undo: Option<StrokeUndo>,
    /// Face count of the base mesh the tables were built for.
    base_faces: usize,
    normals: crate::multires_normals::NormalCache,
}

impl MultiresSculpt {
    /// A session at the stored top level of `stack` (`None` at level 0), chunks of `chunk_faces` base faces.
    pub fn new(base: &Mesh, stack: &LayerStack, chunk_faces: usize) -> Option<MultiresSculpt> {
        let top = stack.top_level();
        if top == 0 {
            return None;
        }
        let mut eval = ChunkedEval::new(base, top, chunk_faces);
        eval.update_all(&stack.final_grids());
        let sharing = Sharing::new(&eval);
        let mesh = Mesh { verts: eval.verts.clone(), faces: eval.plain().faces.clone() };
        let adj = sculpt::adjacency(&mesh);
        let mask = vec![0.0; mesh.verts.len()];
        let shadow = mesh.verts.clone();
        let normals = crate::multires_normals::NormalCache::new(&mesh);
        let mut ms = MultiresSculpt { eval, sharing, mesh, mask, adj, shadow, undo: None, base_faces: base.faces.len(), normals };
        ms.read_mask(stack);
        Some(ms)
    }

    /// Loads the per-vertex mask from the grid masks of `stack` (`subdiv_ccg.masks`); no grid mask means 0.
    fn read_mask(&mut self, stack: &LayerStack) {
        let side = crate::multires_mdisps::SIDE_TOT[self.eval.level()];
        for v in 0..self.mask.len() {
            self.mask[v] = self.sharing.of(v).first().map_or(0.0, |&(c, i)| stack.mask_at(c as usize, i as usize % side, i as usize / side));
        }
    }

    /// Writes the vertex mask back into the grid masks of every grid point that holds the vertex.
    fn write_mask(&self, stack: &mut LayerStack) {
        let side = crate::multires_mdisps::SIDE_TOT[self.eval.level()];
        for v in 0..self.mask.len() {
            let Some(&(c, i)) = self.sharing.of(v).first() else { continue };
            if stack.mask_at(c as usize, i as usize % side, i as usize / side) == self.mask[v] {
                continue;
            }
            stack.ensure_masks();
            for &(c, i) in self.sharing.of(v) {
                stack.masks[c as usize].data[i as usize] = self.mask[v];
            }
        }
    }

    /// The level the session evaluates (the stored top level).
    pub fn level(&self) -> usize {
        self.eval.level()
    }

    /// Keeps `slot` when it already holds a session of the stored top level of `stack` for a base mesh with the same
    /// face count, re-reading the grids (they may have changed since); otherwise builds a new one (`multires_get_level`
    /// changes the level only on a level change, so switching back and forth does not rebuild the chunk tables).
    /// Returns whether a session is available (false at level 0).
    pub fn reuse_or_new(slot: &mut Option<MultiresSculpt>, base: &Mesh, stack: &LayerStack, chunk_faces: usize) -> bool {
        let top = stack.top_level();
        match slot {
            Some(ms) if top > 0 && ms.level() == top && ms.base_faces == base.faces.len() => {
                ms.resync(stack);
                true
            }
            _ => {
                *slot = MultiresSculpt::new(base, stack, chunk_faces);
                slot.is_some()
            }
        }
    }

    /// The smooth normals of the evaluated vertices, kept up to date by `dab` (`BKE_subdiv_ccg_update_normals`).
    pub fn normals(&self) -> &[[f32; 3]] {
        &self.normals.normals
    }

    /// The evaluated vertices at the top level.
    pub fn verts(&self) -> &[[f32; 3]] {
        &self.eval.verts
    }

    /// Starts recording the active layer grids the next dabs write (`sculpt_undo_push_begin`).
    pub fn begin_stroke(&mut self, stack: &LayerStack) {
        self.undo = Some(StrokeUndo::begin(stack));
    }

    /// Ends the stroke; the step swaps the grids back (undo) and forth (redo). `None` when nothing was recorded.
    pub fn end_stroke(&mut self) -> Option<StrokeUndo> {
        self.undo.take().filter(|u| !u.is_empty())
    }

    /// Re-reads the evaluated level from `stack` after its grids were swapped by an undo step.
    pub fn resync(&mut self, stack: &LayerStack) {
        self.eval.update_all(&stack.final_grids());
        self.mesh.verts.clone_from(&self.eval.verts);
        self.shadow.clone_from(&self.eval.verts);
        self.normals = crate::multires_normals::NormalCache::new(&self.mesh);
        self.read_mask(stack);
    }

    /// One dab; the moved vertices go into the active layer. `None` when nothing moved or the active layer cannot
    /// show the stroke (hidden or strength 0): the mesh is then restored.
    #[allow(clippy::too_many_arguments)]
    pub fn dab(&mut self, stack: &mut LayerStack, brush: Brush, center: [f32; 3], radius: f32, strength: f32, invert: bool, symmetry: [bool; 3]) -> Option<Touched> {
        sculpt::dab_masked(&mut self.mesh, &mut self.mask, &self.adj, brush, center, radius, strength, invert, symmetry);
        self.write_mask(stack);
        let moved: Vec<usize> = (0..self.shadow.len()).filter(|&v| self.mesh.verts[v] != self.shadow[v]).collect();
        let mut faces: Vec<usize> = moved.iter().flat_map(|&v| self.sharing.corners_of(v)).map(|c| self.eval.face_of_corner(c)).collect();
        faces.sort_unstable();
        faces.dedup();
        if let (Some(u), false) = (self.undo.as_mut(), moved.is_empty()) {
            u.note(stack, &affected_corners(&self.eval, &self.sharing, &faces));
        }
        let touched = if moved.is_empty() { None } else { stroke(stack, &mut self.eval, &self.sharing, &faces, &self.mesh.verts) };
        match touched {
            Some(_) => {
                moved.iter().for_each(|&v| self.shadow[v] = self.mesh.verts[v]);
                self.normals.update(&self.mesh, &moved);
            }
            None => moved.iter().for_each(|&v| self.mesh.verts[v] = self.shadow[v]),
        }
        touched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(chunk: usize) -> (Mesh, LayerStack, MultiresSculpt) {
        let base = Mesh::grid(4, 4, 2.0);
        let mut s = LayerStack::new(base.faces.iter().map(|f| f.len()).sum());
        s.add_level();
        s.add_level();
        s.add_layer("Detail");
        s.active = 0;
        let ms = MultiresSculpt::new(&base, &s, chunk).unwrap();
        (base, s, ms)
    }

    #[test]
    fn a_dab_changes_the_active_layer_and_only_the_touched_chunks() {
        let (base, mut s, mut ms) = setup(1);
        let detail_before = s.layers[1].clone();
        let layer_before = s.layers[0].clone();
        let total = ms.eval.chunk_count();
        let t = ms.dab(&mut s, Brush::Draw, [-0.9, -0.9, 0.0], 0.35, 1.0, false, [false; 3]).expect("moved");
        assert!(!t.chunks.is_empty() && t.chunks.len() < total, "{} of {total}", t.chunks.len());
        assert_ne!(s.layers[0], layer_before);
        assert_eq!(s.layers[1], detail_before, "other layers unchanged");
        let full = s.evaluate(&base, 2).verts;
        assert!(ms.verts().iter().zip(&full).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)), "cache equals full evaluation");
    }

    #[test]
    fn masked_grid_points_do_not_move_in_a_dab() {
        let (_, mut s, mut ms) = setup(1);
        s.ensure_masks();
        let before = ms.mesh.verts.clone();
        let near = |v: &[f32; 3]| (v[0] + 0.9).hypot(v[1] + 0.9) < 0.35;
        let masked: Vec<usize> = (0..before.len()).filter(|&v| near(&before[v]) && before[v][0] < -0.8).collect();
        assert!(!masked.is_empty());
        for &v in &masked {
            for &(c, i) in ms.sharing.of(v) {
                s.masks[c as usize].data[i as usize] = 1.0;
            }
        }
        ms.resync(&s);
        ms.dab(&mut s, Brush::Draw, [-0.9, -0.9, 0.0], 0.35, 1.0, false, [false; 3]).expect("unmasked points still move");
        assert!(masked.iter().all(|&v| ms.mesh.verts[v] == before[v]), "masked points stay");
        assert!((0..before.len()).any(|v| ms.mesh.verts[v] != before[v]));
        s.add_level();
        assert!(s.masks.iter().any(|m| m.data.iter().any(|&x| x == 1.0)), "mask survives add_level");
    }

    #[test]
    fn normals_follow_a_dab_incrementally() {
        let (_, mut s, mut ms) = setup(1);
        assert_eq!(ms.normals(), &ms.mesh.vertex_normals()[..]);
        ms.dab(&mut s, Brush::Draw, [-0.9, -0.9, 0.0], 0.35, 1.0, false, [false; 3]).expect("moved");
        assert_eq!(ms.normals(), &ms.mesh.vertex_normals()[..]);
    }

    #[test]
    fn the_session_is_reused_for_the_same_level_and_rebuilt_for_a_new_one() {
        let (base, mut s, ms) = setup(2);
        let mut slot = Some(ms);
        let before = slot.as_ref().unwrap().eval.chunk_count();
        slot.as_mut().unwrap().begin_stroke(&s); /* marker that survives only when the session is kept */
        assert!(MultiresSculpt::reuse_or_new(&mut slot, &base, &s, 2));
        assert!(slot.as_ref().unwrap().undo.is_some(), "kept");
        assert_eq!(slot.as_ref().unwrap().eval.chunk_count(), before);
        s.add_level();
        assert!(MultiresSculpt::reuse_or_new(&mut slot, &base, &s, 2));
        assert_eq!(slot.as_ref().unwrap().level(), 3);
        assert!(slot.as_ref().unwrap().undo.is_none(), "rebuilt");
        let mut none = None;
        assert!(!MultiresSculpt::reuse_or_new(&mut none, &base, &LayerStack::new(base.faces.iter().map(|f| f.len()).sum()), 2), "level 0");
    }

    #[test]
    fn a_hidden_active_layer_rejects_the_dab_and_restores_the_mesh() {
        let (_, mut s, mut ms) = setup(2);
        s.layers[0].visible = false;
        let before = ms.mesh.verts.clone();
        assert!(ms.dab(&mut s, Brush::Draw, [0.0, 0.0, 0.0], 0.5, 1.0, false, [false; 3]).is_none());
        assert_eq!(ms.mesh.verts, before);
        assert!(MultiresSculpt::new(&Mesh::grid(3, 3, 1.0), &LayerStack::new(4), 2).is_none(), "level 0");
    }
}

impl std::fmt::Debug for MultiresSculpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MultiresSculpt").field("verts", &self.mesh.verts.len()).finish()
    }
}
