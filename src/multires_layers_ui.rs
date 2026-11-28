//! The "Layers" list of the Multires modifier panel (beyond Blender): a `UI_UL_list`-style list with one row per
//! displacement layer (eye toggle, name, strength) and the side column of buttons (add, remove, move up / down),
//! laid out like `uiTemplateList` (rows of `UI_UNIT_Y`, a button column of `UI_UNIT_X` at the right).
//! Layout, hit-testing and actions are plain functions, tested without a window.

use crate::area::Rcti;
use crate::multires_layers::{LayerStack, Move};

/// Step of the strength field per notch (the slider of a factor property).
pub const STRENGTH_STEP: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Click on the name: makes the layer active.
    Select(usize),
    /// The eye toggle of a row.
    ToggleVisible(usize),
    /// Mouse wheel / arrows on the strength field of a row: notches of `STRENGTH_STEP`, clamped to 0..=1.
    Strength(usize, i32),
    /// Dragging the factor field (`ui_do_but_NUM` / slider): the strength in whole percent, 0..=100.
    StrengthTo(usize, i32),
    /// Double click on the name (`UI_BUT_TEXTEDIT` of the list row): the window opens a text field; the typed
    /// name is applied with `rename`.
    StartRename(usize),
    Add,
    Remove,
    Move(Move),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Eye,
    Name,
    Strength,
    Button(Action),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub rect: Rcti,
    pub part: Part,
    pub row: Option<usize>,
}

/// Cells of the list inside `x0..x1` starting at the top edge `y_top` (y grows downwards), `unit` px per row.
/// Each row: eye (1 unit), name (rest), strength (3 units); the button column spans the list height.
pub fn layout(stack: &LayerStack, x0: i32, x1: i32, y_top: i32, unit: i32) -> Vec<Cell> {
    let n = stack.layers.len() as i32;
    let list_x1 = x1 - unit;
    let mut out = Vec::new();
    for i in 0..n {
        let (ymin, ymax) = (y_top + i * unit, y_top + (i + 1) * unit - 1);
        let r = |xmin, xmax| Rcti { xmin, xmax, ymin, ymax };
        out.push(Cell { rect: r(x0, x0 + unit - 1), part: Part::Eye, row: Some(i as usize) });
        out.push(Cell { rect: r(x0 + unit, list_x1 - 3 * unit - 1), part: Part::Name, row: Some(i as usize) });
        out.push(Cell { rect: r(list_x1 - 3 * unit, list_x1 - 1), part: Part::Strength, row: Some(i as usize) });
    }
    let buttons = [
        Action::Add,
        Action::Remove,
        Action::Move(Move::Up),
        Action::Move(Move::Down),
    ];
    for (k, a) in buttons.into_iter().enumerate() {
        let ymin = y_top + k as i32 * unit;
        out.push(Cell { rect: Rcti { xmin: list_x1, xmax: x1 - 1, ymin, ymax: ymin + unit - 1 }, part: Part::Button(a), row: None });
    }
    out
}

/// Height in px of the list: at least the four buttons.
pub fn height(stack: &LayerStack, unit: i32) -> i32 {
    (stack.layers.len() as i32).max(4) * unit
}

/// The action for a click at `xy` on the cells of `layout()`.
pub fn click(cells: &[Cell], xy: [i32; 2]) -> Option<Action> {
    let c = cells.iter().find(|c| xy[0] >= c.rect.xmin && xy[0] <= c.rect.xmax && xy[1] >= c.rect.ymin && xy[1] <= c.rect.ymax)?;
    match (c.part, c.row) {
        (Part::Eye, Some(i)) => Some(Action::ToggleVisible(i)),
        (Part::Name, Some(i)) => Some(Action::Select(i)),
        (Part::Strength, Some(i)) => Some(Action::Strength(i, 1)),
        (Part::Button(a), _) => Some(a),
        _ => None,
    }
}

/// Strength after dragging the factor field `dx` px (a drag over the whole field is the full range 0..1, as in a
/// slider `UI_BTYPE_NUM_SLIDER`), starting from `start`, rounded to whole percent and clamped.
pub fn drag_strength(start: f32, dx: i32, field_width: i32) -> f32 {
    let v = start + dx as f32 / field_width.max(1) as f32;
    ((v * 100.0).round() / 100.0).clamp(0.0, 1.0)
}

/// The typed name of row `i` (`BLI_uniquename` keeps it unique); false for an empty name or a bad row.
pub fn rename(stack: &mut LayerStack, i: usize, name: &str) -> bool {
    let name = name.trim();
    if i >= stack.layers.len() || name.is_empty() {
        return false;
    }
    let before = stack.layers[i].name.clone();
    stack.rename(i, name);
    stack.layers[i].name != before
}

/// Runs an action on the stack; true when something changed.
pub fn apply(stack: &mut LayerStack, action: Action) -> bool {
    match action {
        Action::Select(i) if i < stack.layers.len() && stack.active != i => {
            stack.active = i;
            true
        }
        Action::ToggleVisible(i) if i < stack.layers.len() => {
            stack.layers[i].visible ^= true;
            true
        }
        Action::Strength(i, n) if i < stack.layers.len() => {
            let s = &mut stack.layers[i].strength;
            let v = ((*s + STRENGTH_STEP * n as f32) * 100.0).round() / 100.0;
            let v = v.clamp(0.0, 1.0);
            let changed = v != *s;
            *s = v;
            changed
        }
        Action::StrengthTo(i, pct) if i < stack.layers.len() => {
            let v = (pct.clamp(0, 100) as f32) / 100.0;
            let changed = stack.layers[i].strength != v;
            stack.layers[i].strength = v;
            changed
        }
        Action::Add => {
            stack.add_layer("Layer");
            true
        }
        Action::Remove => stack.layers.len() > 1 && stack.remove_layer(stack.active),
        Action::Move(d) => stack.move_layer(stack.active, d),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;

    fn centre(c: &Cell) -> [i32; 2] {
        [(c.rect.xmin + c.rect.xmax) / 2, (c.rect.ymin + c.rect.ymax) / 2]
    }

    fn find(cells: &[Cell], part: Part, row: Option<usize>) -> [i32; 2] {
        centre(cells.iter().find(|c| c.part == part && c.row == row).unwrap())
    }

    fn two_layers() -> LayerStack {
        let mut s = LayerStack::new(24);
        s.add_level();
        s.add_level();
        s.add_layer("Detail");
        for d in &mut s.layers[0].grids[0].disps {
            *d = [0.1, 0.0, 0.0];
        }
        for d in &mut s.layers[1].grids[0].disps {
            *d = [0.0, 0.2, 0.0];
        }
        s
    }

    #[test]
    fn one_row_per_layer_and_a_button_column() {
        let s = two_layers();
        let cells = layout(&s, 0, 200, 100, 20);
        assert_eq!(cells.iter().filter(|c| c.part == Part::Name).count(), 2);
        assert_eq!(cells.iter().filter(|c| matches!(c.part, Part::Button(_))).count(), 4);
        assert!(cells.iter().all(|c| c.rect.xmax < 200 && c.rect.ymin >= 100));
        assert_eq!(height(&s, 20), 80);
    }

    #[test]
    fn clicks_select_toggle_and_drive_the_evaluated_mesh() {
        let cube = Mesh::cube(2.0);
        let mut s = two_layers();
        let cells = layout(&s, 0, 200, 0, 20);
        assert_eq!(s.active, 1);
        assert!(apply(&mut s, click(&cells, find(&cells, Part::Name, Some(0))).unwrap()));
        assert_eq!(s.active, 0);
        let shown = s.evaluate(&cube, 2).verts;
        let eye = click(&cells, find(&cells, Part::Eye, Some(1))).unwrap();
        assert_eq!(eye, Action::ToggleVisible(1));
        assert!(apply(&mut s, eye));
        assert_ne!(s.evaluate(&cube, 2).verts, shown, "hiding a layer changes the mesh");
        assert!(apply(&mut s, eye));
        assert_eq!(s.evaluate(&cube, 2).verts, shown);
    }

    #[test]
    fn strength_steps_are_clamped_and_scale_the_layer() {
        let cube = Mesh::cube(2.0);
        let mut s = two_layers();
        let full = s.evaluate(&cube, 2).verts;
        assert!(apply(&mut s, Action::Strength(1, -3)));
        assert_eq!(s.layers[1].strength, 0.7);
        assert_ne!(s.evaluate(&cube, 2).verts, full);
        assert!(apply(&mut s, Action::Strength(1, -20)));
        assert_eq!(s.layers[1].strength, 0.0);
        assert!(!apply(&mut s, Action::Strength(1, -1)));
        assert!(apply(&mut s, Action::Strength(1, 50)));
        assert_eq!(s.layers[1].strength, 1.0);
        assert_eq!(s.evaluate(&cube, 2).verts, full);
    }

    #[test]
    fn add_remove_and_move_buttons() {
        let mut s = two_layers();
        let cells = layout(&s, 0, 200, 0, 20);
        assert!(apply(&mut s, click(&cells, find(&cells, Part::Button(Action::Add), None)).unwrap()));
        assert_eq!((s.layers.len(), s.active, s.layers[2].name.as_str()), (3, 2, "Layer.001"));
        assert!(apply(&mut s, Action::Move(Move::Up)));
        assert_eq!((s.active, s.layers[1].name.as_str()), (1, "Layer.001"));
        assert!(!apply(&mut s, Action::Move(Move::Down)) || s.active == 2);
        assert!(apply(&mut s, click(&cells, find(&cells, Part::Button(Action::Remove), None)).unwrap()));
        assert_eq!(s.layers.len(), 2);
        assert!(apply(&mut s, Action::Remove));
        assert!(!apply(&mut s, Action::Remove), "the last layer stays");
        assert_eq!(s.layers.len(), 1);
    }

    #[test]
    fn clicks_outside_hit_nothing() {
        let s = two_layers();
        let cells = layout(&s, 0, 200, 0, 20);
        assert_eq!(click(&cells, [500, 5]), None);
        assert_eq!(click(&cells, [5, 70]), None);
    }

    #[test]
    fn dragging_the_factor_maps_pixels_to_a_clamped_strength_and_rename_keeps_names_unique() {
        assert_eq!(drag_strength(0.5, 30, 100), 0.8);
        assert_eq!(drag_strength(0.5, 500, 100), 1.0);
        assert_eq!(drag_strength(0.5, -500, 100), 0.0);
        assert_eq!(drag_strength(0.0, 1, 0), 1.0, "zero width does not divide by zero");
        let mut s = two_layers();
        assert!(apply(&mut s, Action::StrengthTo(0, 35)));
        assert_eq!(s.layers[0].strength, 0.35);
        assert!(!apply(&mut s, Action::StrengthTo(0, 35)));
        assert!(rename(&mut s, 1, "  Sculpt  "));
        assert_eq!(s.layers[1].name, "Sculpt");
        assert!(rename(&mut s, 0, "Sculpt"));
        assert_eq!(s.layers[0].name, "Sculpt.001");
        assert!(!rename(&mut s, 0, "   ") && !rename(&mut s, 9, "x"));
        assert!(!apply(&mut s, Action::StartRename(0)), "the window handles it");
    }
}
