//! Undo of a Multires sculpt stroke (`sculpt_undo.cc`: a geometry node stores the data of the touched
//! elements before the stroke and `undo_step_*` swaps it with the current data, so the same step serves undo and
//! redo). Here the stored data are the grids of the active layer for every corner a dab writes (including the
//! neighbouring corners that share boundary points, see `multires_stroke::Sharing`).

use crate::multires_chunks::ChunkedEval;
use crate::multires_layers::LayerStack;
use crate::multires_mdisps::MDisps;
use crate::multires_stroke::Sharing;

/// The grids of the active layer `layer` of the corners a stroke touched, as they were before (or, after a
/// swap, after) the stroke. `saved` is sorted by corner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrokeUndo {
    layer: usize,
    saved: Vec<(usize, MDisps)>,
}

/// The corners whose grids `multires_stroke::stroke` writes for `faces`: every corner holding a vertex of a quad of
/// the grids of `faces`.
pub fn affected_corners(eval: &ChunkedEval, sharing: &Sharing, faces: &[usize]) -> Vec<usize> {
    let per = eval.quads_per_corner();
    let mut verts: Vec<usize> = Vec::new();
    for &f in faces {
        for c in eval.corners_of_face(f) {
            for q in c * per..(c + 1) * per {
                verts.extend(eval.plain().faces[q].iter().map(|&v| v as usize));
            }
        }
    }
    verts.sort_unstable();
    verts.dedup();
    let mut corners: Vec<usize> = verts.iter().flat_map(|&v| sharing.of(v).iter().map(|&(c, _)| c as usize)).collect();
    corners.sort_unstable();
    corners.dedup();
    corners
}

impl StrokeUndo {
    /// A step for the active layer of `stack`.
    pub fn begin(stack: &LayerStack) -> StrokeUndo {
        StrokeUndo { layer: stack.active, saved: Vec::new() }
    }

    /// Records the grids of `corners` that are not recorded yet; call before the dab writes them.
    pub fn note(&mut self, stack: &LayerStack, corners: &[usize]) {
        let Some(layer) = stack.layers.get(self.layer) else { return };
        for &c in corners {
            if let Err(at) = self.saved.binary_search_by_key(&c, |s| s.0) {
                if let Some(g) = layer.grids.get(c) {
                    self.saved.insert(at, (c, g.clone()));
                }
            }
        }
    }

    /// Number of recorded corners.
    pub fn len(&self) -> usize {
        self.saved.len()
    }

    pub fn is_empty(&self) -> bool {
        self.saved.is_empty()
    }

    /// Undo / redo: swaps the recorded grids with the current ones. False when the layer is gone.
    pub fn swap(&mut self, stack: &mut LayerStack) -> bool {
        let Some(layer) = stack.layers.get_mut(self.layer) else { return false };
        if self.saved.iter().any(|(c, _)| *c >= layer.grids.len()) {
            return false;
        }
        for (c, g) in &mut self.saved {
            std::mem::swap(&mut layer.grids[*c], g);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::multires_sculpt::MultiresSculpt;
    use crate::sculpt::Brush;

    fn setup() -> (Mesh, LayerStack, MultiresSculpt) {
        let base = Mesh::grid(4, 4, 2.0);
        let mut s = LayerStack::new(base.faces.iter().map(|f| f.len()).sum());
        s.add_level();
        s.add_level();
        let ms = MultiresSculpt::new(&base, &s, 2).unwrap();
        (base, s, ms)
    }

    #[test]
    fn undo_restores_grids_and_evaluated_verts_and_redo_repeats_the_stroke() {
        let (base, mut s, mut ms) = setup();
        let before = s.clone();
        let verts_before = s.evaluate(&base, 2).verts;
        ms.begin_stroke(&s);
        for x in [-0.9, -0.7] {
            ms.dab(&mut s, Brush::Draw, [x, -0.9, 0.0], 0.35, 1.0, false, [false; 3]).expect("moved");
        }
        let mut step = ms.end_stroke().unwrap();
        assert!(!step.is_empty());
        let after = s.clone();
        let verts_after = s.evaluate(&base, 2).verts;
        assert_ne!(verts_after, verts_before);
        assert!(step.swap(&mut s));
        assert_eq!(s, before);
        assert_eq!(s.evaluate(&base, 2).verts, verts_before);
        ms.resync(&s);
        assert_eq!(ms.verts(), &verts_before[..]);
        assert!(step.swap(&mut s));
        assert_eq!(s, after);
        assert_eq!(s.evaluate(&base, 2).verts, verts_after);
    }

    #[test]
    fn only_touched_corners_are_stored() {
        let (_, mut s, mut ms) = setup();
        ms.begin_stroke(&s);
        ms.dab(&mut s, Brush::Draw, [-0.9, -0.9, 0.0], 0.2, 1.0, false, [false; 3]).expect("moved");
        let step = ms.end_stroke().unwrap();
        assert!(step.len() > 0 && step.len() < s.layers[0].grids.len(), "{} of {}", step.len(), s.layers[0].grids.len());
    }
}
