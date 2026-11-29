//! Widget model of the Multires modifier panel (`panel_register`, MOD_multires.cc): the main panel and the
//! Subdivision, Shape, Generate and Advanced subpanels, built from `MultiresSettings::sections()` with the
//! number fields, toggles, dropdowns and operator buttons of the modifier panel (`modifier_panel::Style`).
//! Property edits clamp like RNA (`rna_MultiresModifier_level_range`, quality range 1..10). Pure functions.

use crate::area::Rcti;
use crate::modifier_panel::Style;
use crate::multires_settings::{Action as Op, BoundarySmooth, MultiresModifier, Row, UvSmooth};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Viewport,
    Sculpt,
    Render,
    Quality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    SculptBaseMesh,
    OptimalDisplay,
    Creases,
    CustomNormals,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `<` / `>` of a number field: `delta` steps.
    Adjust(Field, i32),
    /// Typed value of a number field.
    Set(Field, i32),
    Toggle(Flag),
    CycleUvSmooth,
    CycleBoundarySmooth,
    Run(Op),
    /// Header of subpanel `i` (0 is the main panel, which has no header).
    ToggleSection(usize),
    /// A click inside the Layers subpanel list (beyond Blender, `multires_layers_ui`).
    Layer(crate::multires_layers_ui::Action),
    /// Header of the Layers subpanel.
    ToggleLayers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub rect: Rcti,
    pub label: String,
    pub style: Style,
    pub action: Option<Action>,
    /// `enabled_set(false)`: drawn grey, no action.
    pub enabled: bool,
    /// `active_set(false)`: drawn dimmed, still usable.
    pub active: bool,
}

pub const QUALITY_RANGE: (i32, i32) = (1, 10);

fn field_of(label: &str) -> Option<Field> {
    Some(match label {
        "Levels Viewport" => Field::Viewport,
        "Sculpt" => Field::Sculpt,
        "Render" => Field::Render,
        "Quality" => Field::Quality,
        _ => return None,
    })
}

fn flag_of(label: &str) -> Option<Flag> {
    Some(match label {
        "Sculpt Base Mesh" => Flag::SculptBaseMesh,
        "Optimal Display" => Flag::OptimalDisplay,
        "Use Creases" => Flag::Creases,
        "Use Custom Normals" => Flag::CustomNormals,
        _ => return None,
    })
}

pub fn get(m: &MultiresModifier, f: Field) -> i32 {
    let l = &m.settings.levels;
    match f {
        Field::Viewport => l.lvl,
        Field::Sculpt => l.sculptlvl,
        Field::Render => l.renderlvl,
        Field::Quality => m.settings.quality,
    }
}

pub fn flag(m: &MultiresModifier, f: Flag) -> bool {
    let s = &m.settings;
    match f {
        Flag::SculptBaseMesh => s.use_sculpt_base_mesh,
        Flag::OptimalDisplay => s.show_only_control_edges,
        Flag::Creases => s.use_creases,
        Flag::CustomNormals => s.use_custom_normals,
    }
}

fn uv_label(u: UvSmooth) -> &'static str {
    match u {
        UvSmooth::None => "None, UVs are not smoothed",
        UvSmooth::PreserveCorners => "Keep Corners",
        UvSmooth::PreserveCornersAndJunctions => "Keep Corners, Junctions",
        UvSmooth::PreserveCornersJunctionsAndConcave => "Keep Corners, Junctions, Concave",
        UvSmooth::PreserveBoundaries => "Keep Boundaries",
        UvSmooth::All => "All",
    }
}

fn boundary_label(b: BoundarySmooth) -> &'static str {
    match b {
        BoundarySmooth::PreserveCorners => "Keep Corners",
        BoundarySmooth::All => "All",
    }
}

/// The widgets of the panel inside `x0..x1` from the top edge `y_top` (y grows downwards), `unit` px per row,
/// `gap` between rows. `collapsed[i]` hides the rows of section `i` (1..=4).
pub fn widgets(m: &MultiresModifier, sculpt_mode: bool, edit_mode: bool, is_external: bool, collapsed: [bool; 5], x0: i32, x1: i32, y_top: i32, unit: i32, gap: i32) -> Vec<Widget> {
    let mut out = Vec::new();
    let mut y = y_top;
    let mut push = |out: &mut Vec<Widget>, y: &mut i32, xa: i32, xb: i32, label: String, style: Style, action: Option<Action>, enabled: bool, active: bool| {
        out.push(Widget { rect: Rcti { xmin: xa, xmax: xb, ymin: *y, ymax: *y + unit - 1 }, label, style, action, enabled, active });
    };
    for (si, sec) in m.settings.sections(sculpt_mode, edit_mode, is_external).iter().enumerate() {
        if si > 0 {
            let style = if collapsed[si] { Style::DisclosureClosed } else { Style::DisclosureOpen };
            push(&mut out, &mut y, x0, x0 + unit - 1, String::new(), style, Some(Action::ToggleSection(si)), true, true);
            push(&mut out, &mut y, x0 + unit, x1, sec.title.to_string(), Style::Title, Some(Action::ToggleSection(si)), true, true);
            y += unit + gap;
            if collapsed[si] {
                continue;
            }
        }
        for r in &sec.rows {
            row_widgets(m, r, &mut out, &mut y, x0, x1, unit, &mut push);
            y += unit + gap;
        }
    }
    out
}

type Push<'a> = dyn FnMut(&mut Vec<Widget>, &mut i32, i32, i32, String, Style, Option<Action>, bool, bool) + 'a;

#[allow(clippy::too_many_arguments)]
fn row_widgets(m: &MultiresModifier, r: &Row, out: &mut Vec<Widget>, y: &mut i32, x0: i32, x1: i32, unit: i32, push: &mut Push) {
    let (en, ac) = (r.enabled, r.active);
    if let Some(f) = field_of(r.label) {
        let text = format!("{}: {}", r.label, get(m, f));
        push(out, y, x0 + unit, x1 - unit, text, Style::NumField, Some(Action::Set(f, get(m, f))).filter(|_| en), en, ac);
        push(out, y, x0, x0 + unit - 1, "<".into(), Style::NumArrowL, Some(Action::Adjust(f, -1)).filter(|_| en), en, ac);
        push(out, y, x1 - unit + 1, x1, ">".into(), Style::NumArrowR, Some(Action::Adjust(f, 1)).filter(|_| en), en, ac);
    } else if let Some(fl) = flag_of(r.label) {
        let style = if flag(m, fl) { Style::Selected } else { Style::Button };
        push(out, y, x0, x1, r.label.to_string(), style, Some(Action::Toggle(fl)).filter(|_| en), en, ac);
    } else if r.label == "UV Smooth" {
        push(out, y, x0, x1, format!("{}\t{}", r.label, uv_label(m.settings.uv_smooth)), Style::DropBox, Some(Action::CycleUvSmooth).filter(|_| en), en, ac);
    } else if r.label == "Boundary Smooth" {
        push(out, y, x0, x1, format!("{}\t{}", r.label, boundary_label(m.settings.boundary_smooth)), Style::DropBox, Some(Action::CycleBoundarySmooth).filter(|_| en), en, ac);
    } else {
        push(out, y, x0, x1, r.label.to_string(), Style::Button, r.action.map(Action::Run).filter(|_| en), en, ac);
    }
}

/// The Layers subpanel under the Advanced one: disclosure header, then the `multires_layers_ui` list (eye, name,
/// strength per layer, add / remove / move buttons); the active layer is drawn `Selected`. Returns the widgets and
/// the y below the subpanel.
pub fn layers_widgets(m: &MultiresModifier, collapsed: bool, x0: i32, x1: i32, y_top: i32, unit: i32, gap: i32) -> (Vec<Widget>, i32) {
    use crate::multires_layers_ui::{self as ui, Action as A, Part};
    let w = |rect, label: String, style, action| Widget { rect, label, style, action, enabled: true, active: true };
    let hdr = |x, xm| Rcti { xmin: x, xmax: xm, ymin: y_top, ymax: y_top + unit - 1 };
    let (st, act) = (if collapsed { Style::DisclosureClosed } else { Style::DisclosureOpen }, Some(Action::ToggleLayers));
    let mut out = vec![w(hdr(x0, x0 + unit - 1), String::new(), st, act), w(hdr(x0 + unit, x1), "Layers".into(), Style::Title, act)];
    let mut y = y_top + unit + gap;
    if !collapsed {
        for c in ui::layout(&m.layers, x0, x1, y, unit) {
            let l = c.row.map(|i| &m.layers.layers[i]);
            let (label, style) = match (c.part, l) {
                (Part::Eye, Some(l)) => ("".to_string(), if l.visible { Style::Selected } else { Style::Button }),
                (Part::Name, Some(l)) => (l.name.clone(), if c.row == Some(m.layers.active) { Style::Selected } else { Style::Field }),
                (Part::Strength, Some(l)) => (format!("{:.2}", l.strength), Style::NumField),
                (Part::Button(a), _) => (match a { A::Add => "+", A::Remove => "-", A::Move(crate::multires_layers::Move::Up) => "^", _ => "v" }.to_string(), Style::Button),
                _ => continue,
            };
            let action = match c.part { Part::Button(a) => a, _ => ui::click(&[c], [c.rect.xmin, c.rect.ymin]).unwrap() };
            out.push(w(c.rect, label, style, Some(Action::Layer(action))));
        }
        y += ui::height(&m.layers, unit) + gap;
    }
    (out, y)
}

/// One row of the Properties editor body of a Multires modifier `i` (`modifier_panel` rows): `open[k]` is the state of
/// subpanel `k` (Subdivision, Shape, Generate, Advanced, Layers). Header clicks become `Action::ToggleSubpanel`.
pub type Part = (i32, i32, String, Style, Option<crate::modifier_panel::Action>, bool);

/// `sculpt_mode` / `edit_mode` are the object's mode (`OB_MODE_SCULPT`, `OB_MODE_EDIT`): they set the enabled state of
/// Sculpt Base Mesh and of the operator buttons, and the sculpt mode the clicks run in.
#[allow(clippy::too_many_arguments)]
pub fn rows(m: &MultiresModifier, i: usize, open: [bool; 5], sculpt_mode: bool, edit_mode: bool, x0: i32, x1: i32, unit: i32) -> Vec<Vec<Part>> {
    use crate::modifier_panel::Action as P;
    let collapsed = [false, !open[0], !open[1], !open[2], !open[3]];
    let mut ws = widgets(m, sculpt_mode, edit_mode, false, collapsed, x0, x1, 0, unit, 0);
    let y = ws.iter().map(|w| w.rect.ymax + 1).max().unwrap_or(0);
    ws.extend(layers_widgets(m, !open[4], x0, x1, y, unit, 0).0);
    let mut ys: Vec<i32> = ws.iter().map(|w| w.rect.ymin).collect();
    ys.sort_unstable();
    ys.dedup();
    ys.into_iter()
        .map(|y| {
            ws.iter()
                .filter(|w| w.rect.ymin == y)
                .map(|w| {
                    let action = w.action.filter(|_| w.enabled).map(|a| match a {
                        Action::ToggleSection(si) => P::ToggleSubpanel(i, si - 1),
                        Action::ToggleLayers => P::ToggleSubpanel(i, 4),
                        a => P::Multires(i, a, sculpt_mode),
                    });
                    (w.rect.xmin, w.rect.xmax, w.label.clone(), w.style, action, w.label.chars().count() <= 1)
                })
                .collect()
        })
        .collect()
}

/// The action of the enabled widget under `xy`.
pub fn hit(ws: &[Widget], xy: [i32; 2]) -> Option<Action> {
    ws.iter().find(|w| xy[0] >= w.rect.xmin && xy[0] <= w.rect.xmax && xy[1] >= w.rect.ymin && xy[1] <= w.rect.ymax).and_then(|w| w.action)
}

/// Runs a panel action; true when the modifier changed.
pub fn apply(m: &mut MultiresModifier, a: Action, sculpt_mode: bool) -> bool {
    let before = m.clone();
    match a {
        Action::Adjust(f, d) => set(m, f, get(m, f) + d),
        Action::Set(f, v) => set(m, f, v),
        Action::Toggle(fl) => {
            let s = &mut m.settings;
            match fl {
                Flag::SculptBaseMesh => s.use_sculpt_base_mesh ^= true,
                Flag::OptimalDisplay => s.show_only_control_edges ^= true,
                Flag::Creases => s.use_creases ^= true,
                Flag::CustomNormals => s.use_custom_normals ^= true,
            }
        }
        Action::CycleUvSmooth => {
            use UvSmooth::*;
            let all = [None, PreserveCorners, PreserveCornersAndJunctions, PreserveCornersJunctionsAndConcave, PreserveBoundaries, All];
            let i = all.iter().position(|u| *u == m.settings.uv_smooth).unwrap_or(0);
            m.settings.uv_smooth = all[(i + 1) % all.len()];
        }
        Action::CycleBoundarySmooth => {
            m.settings.boundary_smooth = match m.settings.boundary_smooth {
                BoundarySmooth::All => BoundarySmooth::PreserveCorners,
                BoundarySmooth::PreserveCorners => BoundarySmooth::All,
            };
        }
        Action::Run(Op::Subdivide(mode)) => m.subdivide(mode, sculpt_mode),
        Action::Run(Op::DeleteHigher) => m.settings.delete_higher(),
        /* The other operators need the mesh (reshape, apply base ...) and are run by the caller. */
        Action::Layer(a) => return crate::multires_layers_ui::apply(&mut m.layers, a),
        Action::Run(_) | Action::ToggleSection(_) | Action::ToggleLayers => return false,
    }
    *m != before
}

fn set(m: &mut MultiresModifier, f: Field, v: i32) {
    let l = &mut m.settings.levels;
    match f {
        Field::Viewport => l.set_level(v),
        Field::Sculpt => l.set_sculpt_level(v),
        Field::Render => l.set_render_level(v),
        Field::Quality => m.settings.quality = v.clamp(QUALITY_RANGE.0, QUALITY_RANGE.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multires_settings::SubdivideMode;

    fn labels(ws: &[Widget]) -> Vec<String> {
        ws.iter().filter(|w| !w.label.is_empty() && w.style != Style::NumArrowL && w.style != Style::NumArrowR).map(|w| w.label.split('\t').next().unwrap().split(':').next().unwrap().to_string()).collect()
    }

    fn ws(m: &MultiresModifier, collapsed: [bool; 5]) -> Vec<Widget> {
        widgets(m, true, false, false, collapsed, 0, 300, 0, 20, 4)
    }

    #[test]
    fn widget_list_matches_sections() {
        let m = MultiresModifier::new(24);
        let got = labels(&ws(&m, [false; 5]));
        let mut want = Vec::new();
        for (i, s) in m.settings.sections(true, false, false).iter().enumerate() {
            if i > 0 {
                want.push(s.title.to_string());
            }
            want.extend(s.rows.iter().map(|r| r.label.to_string()));
        }
        assert_eq!(got, want);
    }

    #[test]
    fn layers_subpanel_lists_layers_and_add_button_adds_one() {
        let mut m = MultiresModifier::new(24);
        let (w, _) = layers_widgets(&m, false, 0, 300, 0, 20, 4);
        assert_eq!(w[1].label, "Layers");
        assert!(w.iter().any(|x| x.label == "Layer" && x.style == Style::Selected), "active layer shown");
        let add = w.iter().find(|x| x.label == "+").unwrap();
        let a = hit(&w, [add.rect.xmin + 1, add.rect.ymin + 1]).unwrap();
        let n = m.layers.layers.len();
        assert!(apply(&mut m, a, false));
        assert_eq!(m.layers.layers.len(), n + 1);
        let (w, _) = layers_widgets(&m, true, 0, 300, 0, 20, 4);
        assert_eq!(w.len(), 2, "collapsed keeps the header only");
    }

    #[test]
    fn collapsed_sections_hide_their_rows_but_keep_the_header() {
        let m = MultiresModifier::new(24);
        let all = labels(&ws(&m, [false; 5])).len();
        let got = labels(&ws(&m, [false, true, true, true, true]));
        assert_eq!(got, ["Levels Viewport", "Sculpt", "Render", "Sculpt Base Mesh", "Optimal Display", "Subdivision", "Shape", "Generate", "Advanced"]);
        assert!(got.len() < all);
    }

    #[test]
    fn editing_levels_clamps_to_the_total_level() {
        let mut m = MultiresModifier::new(24);
        assert!(!apply(&mut m, Action::Adjust(Field::Viewport, 1), false), "totlvl 0 allows only 0");
        m.subdivide(SubdivideMode::CatmullClark, false);
        m.subdivide(SubdivideMode::CatmullClark, false);
        assert_eq!(m.settings.levels.totlvl, 2);
        assert!(apply(&mut m, Action::Set(Field::Viewport, -4), false));
        assert_eq!(get(&m, Field::Viewport), 0);
        assert!(apply(&mut m, Action::Set(Field::Viewport, 9), false));
        assert_eq!(get(&m, Field::Viewport), 2);
        assert!(apply(&mut m, Action::Adjust(Field::Sculpt, -9), false));
        assert_eq!(get(&m, Field::Sculpt), 0);
        assert!(apply(&mut m, Action::Set(Field::Quality, 99), false));
        assert_eq!(get(&m, Field::Quality), 10);
        assert!(apply(&mut m, Action::Set(Field::Quality, -3), false));
        assert_eq!(get(&m, Field::Quality), 1);
    }

    #[test]
    fn toggles_enums_and_buttons_edit_the_settings() {
        let mut m = MultiresModifier::new(24);
        assert!(apply(&mut m, Action::Toggle(Flag::OptimalDisplay), false));
        assert!(!m.settings.show_only_control_edges);
        assert!(apply(&mut m, Action::CycleBoundarySmooth, false));
        assert_eq!(m.settings.boundary_smooth, BoundarySmooth::PreserveCorners);
        assert!(apply(&mut m, Action::CycleUvSmooth, false));
        assert_eq!(m.settings.uv_smooth, UvSmooth::All);
        assert!(apply(&mut m, Action::Run(Op::Subdivide(SubdivideMode::CatmullClark)), false));
        assert_eq!((m.settings.levels.totlvl, m.layers.top_level()), (1, 1));
        assert!(!apply(&mut m, Action::Run(Op::Reshape), false));
    }

    #[test]
    fn disabled_rows_have_no_action_and_clicks_find_widgets() {
        let m = MultiresModifier::new(24);
        let edit = widgets(&m, false, true, false, [false; 5], 0, 300, 0, 20, 4);
        assert!(edit.iter().filter(|w| w.label == "Subdivide" || w.label == "Reshape").all(|w| w.action.is_none() && !w.enabled));
        let obj = ws(&m, [false; 5]);
        let sub = obj.iter().find(|w| w.label == "Subdivide").unwrap();
        let c = [(sub.rect.xmin + sub.rect.xmax) / 2, (sub.rect.ymin + sub.rect.ymax) / 2];
        assert_eq!(hit(&obj, c), Some(Action::Run(Op::Subdivide(SubdivideMode::CatmullClark))));
        assert_eq!(hit(&obj, [-5, -5]), None);
    }
}
