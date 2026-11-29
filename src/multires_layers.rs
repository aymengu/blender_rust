//! Multires displacement layers (beyond Blender, which stores a single `CD_MDISPS` layer).
//!
//! Each layer is a named set of delta grids (as in `multires_evaluate.rs`) with a strength and a visibility
//! flag; the grids the modifier evaluates are the sum of `strength * grid` over the visible layers, so
//! zero strength or a hidden layer contributes nothing. Sculpting writes into the active layer. Subdividing
//! upsamples every layer (`multires.cc` `multiresModifier_subdivide` keeps the one layer's grids the same way).
//! Names are made unique like `BLI_uniquename` ("Layer", "Layer.001", ...). The list UI follows the
//! `UI_UL_list` pattern of Blender (rows plus add / remove / move buttons).

use crate::mesh::Mesh;
use crate::multires_evaluate::{deltas_from_vertcos, evaluate};
use crate::multires_gridmask::GridMask;
use crate::multires_mdisps::MDisps;
use crate::multires_subdivide::upsample_grid;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub strength: f32,
    pub visible: bool,
    pub grids: Vec<MDisps>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerStack {
    corners: usize,
    top: usize,
    pub layers: Vec<Layer>,
    pub active: usize,
    /// Per-corner grid paint mask (`CD_GRID_PAINT_MASK`); empty until a mask is created.
    pub masks: Vec<GridMask>,
}

/// One row of the list: what the UIList draws.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerRow {
    pub name: String,
    pub strength: f32,
    pub visible: bool,
    pub active: bool,
}

/// Move direction of the list's specials menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
}

impl LayerStack {
    /// A stack for a base mesh with `corners` face corners, with one empty layer "Layer".
    pub fn new(corners: usize) -> LayerStack {
        let mut s = LayerStack { corners, top: 0, layers: Vec::new(), active: 0, masks: Vec::new() };
        s.add_layer("Layer");
        s
    }

    /// A stack whose first layer holds `grids` (delta grids of level `top`), e.g. after Rebuild Subdivisions.
    pub fn from_grids(top: usize, grids: Vec<MDisps>) -> LayerStack {
        let mut s = LayerStack::new(grids.len());
        s.top = top;
        s.layers[0].grids = grids;
        s
    }

    /// The same stack with the grids dropped: names, strengths and visibility only, for drawing the panel without
    /// copying the displacement data of a dense mesh.
    pub fn without_grids(&self) -> LayerStack {
        let layers = self.layers.iter().map(|l| Layer { name: l.name.clone(), strength: l.strength, visible: l.visible, grids: Vec::new() }).collect();
        LayerStack { corners: self.corners, top: self.top, layers, active: self.active, masks: self.masks.clone() }
    }

    /// Creates the zeroed grid masks at the stored top level when none exist.
    pub fn ensure_masks(&mut self) {
        if self.masks.is_empty() && self.top > 0 {
            self.masks = vec![GridMask::new(self.top); self.corners];
        }
    }

    /// Mask value of point (x, y) of corner grid `corner` at the stored top level (0 without a mask).
    pub fn mask_at(&self, corner: usize, x: usize, y: usize) -> f32 {
        self.masks.get(corner).map_or(0.0, |m| m.sample(self.top, x, y))
    }

    /// Stored top level.
    pub fn top_level(&self) -> usize {
        self.top
    }

    fn unique_name(&self, base: &str) -> String {
        let taken = |n: &str| self.layers.iter().any(|l| l.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (1..).map(|i| format!("{base}.{i:03}")).find(|n| !taken(n)).unwrap()
    }

    fn zero_grids(&self) -> Vec<MDisps> {
        if self.top == 0 {
            vec![MDisps::default(); self.corners]
        } else {
            vec![MDisps::new(self.top); self.corners]
        }
    }

    /// Adds a zero layer after the last and makes it active; returns its index.
    pub fn add_layer(&mut self, name: &str) -> usize {
        let name = self.unique_name(if name.is_empty() { "Layer" } else { name });
        let grids = self.zero_grids();
        self.layers.push(Layer { name, strength: 1.0, visible: true, grids });
        self.active = self.layers.len() - 1;
        self.active
    }

    /// Removes layer `i` (and only its offsets); the active index follows.
    pub fn remove_layer(&mut self, i: usize) -> bool {
        if i >= self.layers.len() {
            return false;
        }
        self.layers.remove(i);
        if self.active > i || self.active >= self.layers.len() {
            self.active = self.active.saturating_sub(1).min(self.layers.len().saturating_sub(1));
        }
        true
    }

    /// Reorders layer `i`; the active layer stays the same layer.
    pub fn move_layer(&mut self, i: usize, dir: Move) -> bool {
        let j = match dir {
            Move::Up if i > 0 => i - 1,
            Move::Down if i + 1 < self.layers.len() => i + 1,
            _ => return false,
        };
        self.layers.swap(i, j);
        if self.active == i {
            self.active = j;
        } else if self.active == j {
            self.active = i;
        }
        true
    }

    pub fn rename(&mut self, i: usize, name: &str) {
        if i < self.layers.len() && !name.is_empty() {
            let unique = {
                let mut others = self.without_grids();
                others.layers.remove(i);
                others.unique_name(name)
            };
            self.layers[i].name = unique;
        }
    }

    /// Subdivide: level 0 -> 1 starts every layer at zero, higher levels upsample each layer's grids.
    pub fn add_level(&mut self) {
        if self.top == 0 {
            self.top = 1;
            for l in &mut self.layers {
                l.grids = vec![MDisps::new(1); self.corners];
            }
            if !self.masks.is_empty() {
                self.masks = vec![GridMask::new(1); self.corners];
            }
        } else {
            self.top += 1;
            self.masks = self.masks.iter().map(GridMask::upsample).collect();
            for l in &mut self.layers {
                for g in &mut l.grids {
                    *g = upsample_grid(g);
                }
            }
        }
    }

    /// `multires_del_higher()`: every layer drops the levels above `keep` (the grids of `keep` stay).
    pub fn delete_levels_above(&mut self, keep: usize) {
        while self.top > keep {
            self.masks.iter_mut().for_each(|m| m.downsample(self.top - 1));
            for l in &mut self.layers {
                for g in &mut l.grids {
                    *g = crate::multires_settings::downsample(g);
                }
            }
            self.top -= 1;
        }
    }

    /// Sum of `strength * grid` over the visible layers.
    pub fn final_grids(&self) -> Vec<MDisps> {
        let mut out = self.zero_grids();
        for l in self.layers.iter().filter(|l| l.visible && l.strength != 0.0) {
            for (o, g) in out.iter_mut().zip(&l.grids) {
                for (a, b) in o.disps.iter_mut().zip(&g.disps) {
                    *a = [a[0] + b[0] * l.strength, a[1] + b[1] * l.strength, a[2] + b[2] * l.strength];
                }
            }
        }
        out
    }

    /// `final_grids()[corner]` alone, for strokes that touch few corners.
    pub fn final_grid(&self, corner: usize) -> MDisps {
        let mut out = if self.top == 0 { MDisps::default() } else { MDisps::new(self.top) };
        for l in self.layers.iter().filter(|l| l.visible && l.strength != 0.0) {
            for (a, b) in out.disps.iter_mut().zip(&l.grids[corner].disps) {
                *a = [a[0] + b[0] * l.strength, a[1] + b[1] * l.strength, a[2] + b[2] * l.strength];
            }
        }
        out
    }

    /// The mesh the modifier shows at `level`.
    pub fn evaluate(&self, base: &Mesh, level: usize) -> Mesh {
        evaluate(base, &self.final_grids(), level)
    }

    /// A sculpt stroke: `positions` are the wanted vertices at the top level; the active layer takes the
    /// difference to what the other layers already give. Fails when the active layer is hidden or has
    /// strength 0 (it could not show the stroke) or the sizes do not match.
    pub fn sculpt_into_active(&mut self, base: &Mesh, positions: &[[f32; 3]]) -> bool {
        let Some(active) = self.layers.get(self.active) else { return false };
        if self.top == 0 || !active.visible || active.strength == 0.0 {
            return false;
        }
        let Some(wanted) = deltas_from_vertcos(base, self.top, positions) else { return false };
        let strength = active.strength;
        let others: Vec<MDisps> = {
            let mut s = self.clone();
            s.layers[self.active].visible = false;
            s.final_grids()
        };
        let layer = &mut self.layers[self.active];
        for ((g, w), o) in layer.grids.iter_mut().zip(&wanted).zip(&others) {
            for ((d, w), o) in g.disps.iter_mut().zip(&w.disps).zip(&o.disps) {
                *d = [(w[0] - o[0]) / strength, (w[1] - o[1]) / strength, (w[2] - o[2]) / strength];
            }
        }
        true
    }

    /// The list rows, top to bottom.
    pub fn rows(&self) -> Vec<LayerRow> {
        self.layers
            .iter()
            .enumerate()
            .map(|(i, l)| LayerRow { name: l.name.clone(), strength: l.strength, visible: l.visible, active: i == self.active })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_survive_add_level_and_delete_levels() {
        let mut s = LayerStack::new(4);
        s.add_level();
        s.ensure_masks();
        s.masks[2].data[0] = 1.0;
        s.add_level();
        assert_eq!((s.masks[2].level, s.mask_at(2, 0, 0), s.mask_at(1, 0, 0)), (2, 1.0, 0.0));
        s.delete_levels_above(1);
        assert_eq!((s.masks[2].level, s.mask_at(2, 0, 0)), (1, 1.0));
    }

    fn stack_with_two() -> (Mesh, LayerStack) {
        let cube = Mesh::cube(2.0);
        let mut s = LayerStack::new(24);
        s.add_level();
        s.add_level();
        s.add_layer("Detail");
        s.layers[0].grids[0].disps[8] = [1.0, 0.0, 0.0];
        s.layers[1].grids[0].disps[8] = [0.0, 2.0, 0.0];
        (cube, s)
    }

    #[test]
    fn two_layers_sum_and_strength_scales() {
        let (_, mut s) = stack_with_two();
        assert_eq!(s.final_grids()[0].disps[8], [1.0, 2.0, 0.0]);
        s.layers[1].strength = 0.5;
        assert_eq!(s.final_grids()[0].disps[8], [1.0, 1.0, 0.0]);
    }

    #[test]
    fn zero_strength_or_hidden_layer_contributes_nothing() {
        let (cube, mut s) = stack_with_two();
        s.layers[1].strength = 0.0;
        assert_eq!(s.final_grids()[0].disps[8], [1.0, 0.0, 0.0]);
        s.layers[1].strength = 1.0;
        s.layers[1].visible = false;
        assert_eq!(s.final_grids()[0].disps[8], [1.0, 0.0, 0.0]);
        s.layers[0].visible = false;
        assert_eq!(s.evaluate(&cube, 2).verts, cube.subdivided(2).verts);
    }

    #[test]
    fn removing_a_layer_removes_only_its_offsets() {
        let (_, mut s) = stack_with_two();
        assert!(s.remove_layer(1));
        assert_eq!(s.final_grids()[0].disps[8], [1.0, 0.0, 0.0]);
        assert_eq!((s.layers.len(), s.active), (1, 0));
        assert!(!s.remove_layer(5));
    }

    #[test]
    fn sculpt_writes_into_the_active_layer_only() {
        let (cube, mut s) = stack_with_two();
        let mut pos = s.evaluate(&cube, 2).verts;
        pos[3] = [pos[3][0] + 0.2, pos[3][1] + 0.2, pos[3][2] - 0.4];
        let first_before = s.layers[0].clone();
        assert!(s.sculpt_into_active(&cube, &pos));
        assert_eq!(s.layers[0], first_before);
        assert_eq!(s.evaluate(&cube, 2).verts, pos);
        s.layers[1].visible = false;
        assert_ne!(s.evaluate(&cube, 2).verts[3], pos[3]);
        assert!(!s.sculpt_into_active(&cube, &pos)); // hidden active layer cannot take a stroke
    }

    #[test]
    fn layers_survive_subdivision() {
        let (cube, mut s) = stack_with_two();
        let at2 = s.evaluate(&cube, 2).verts;
        s.add_level();
        assert_eq!(s.top_level(), 3);
        assert!(s.layers.iter().all(|l| l.grids[0].level() == 3));
        // The displaced point (2,2) of the level 2 grid is (4,4) at level 3.
        assert_eq!(s.final_grids()[0].disps[4 * 5 + 4], [1.0, 2.0, 0.0]);
        assert_eq!(at2.len(), cube.subdivided(2).verts.len());
    }

    #[test]
    fn list_rows_names_and_moves() {
        let (_, mut s) = stack_with_two();
        s.add_layer("Detail");
        assert_eq!(s.layers[2].name, "Detail.001");
        s.rename(0, "Detail");
        assert_eq!(s.layers[0].name, "Detail.002");
        assert!(s.move_layer(2, Move::Up));
        assert_eq!((s.layers[1].name.as_str(), s.active), ("Detail.001", 1));
        assert!(!s.move_layer(0, Move::Up) && !s.move_layer(2, Move::Down));
        let rows = s.rows();
        assert_eq!(rows.iter().filter(|r| r.active).count(), 1);
    }
}
