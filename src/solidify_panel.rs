//! Body of the Solidify modifier panel in the Modifiers tab (`panel_draw`, MOD_solidify.cc:70) in Simple mode, the
//! only mode the Rust modifier evaluates: Mode, Thickness (the editable main value), Offset, Even Thickness, the Rim
//! column (Fill, Only Rim), a separator, Vertex Group with its invert toggle (`modifier_vgroup_ui`,
//! MOD_ui_common.cc:124) and Factor, then the closed Normals, Materials, Edge Data, Thickness Clamp and Output Vertex
//! Groups subpanel headers (`panel_register`, MOD_solidify.cc:218). Values from `Modifier::Solidify` over the
//! `SolidifySettings` defaults (Fill on, Only Rim off, no vertex group, Factor 0).
//! Deviations: only Thickness and Even Thickness are editable; the other checkboxes and the subpanels do not react
//! to clicks yet; inactive rows are not
//! greyed.

use crate::array_panel::{check, header, value_row};
use crate::mirror_panel::Part;
use crate::modifier_panel::{number, Action, Style};
use crate::solidify_settings::SolidifySettings;

/// `SolidifySettings` of a `Modifier::Solidify`.
pub fn settings(thickness: f32, offset: f32, even: bool) -> SolidifySettings {
    SolidifySettings { thickness, offset, use_even_offset: even, ..SolidifySettings::default() }
}

/// Rows of the body of modifier `i`; an empty row is a separator.
pub fn rows(s: &SolidifySettings, i: usize, x0: i32, x1: i32, unit: i32, field: (&str, bool)) -> Vec<Vec<Part>> {
    let fx0 = x0 + ((x1 - x0) as f32 * 0.4).round() as i32;
    let label = |t: &str| (x0, fx0 - 1, t.to_string(), Style::PropLabel, None, false);
    let cb = |heading: &str, on: bool, text: &str, click: Option<Action>| {
        let mut r = if heading.is_empty() { vec![] } else { vec![label(heading)] };
        r.push((fx0, fx0 + unit - 1, check(on), Style::Field, click, true));
        r.push((fx0 + unit + unit / 4, x1, text.to_string(), Style::Title, None, false));
        r
    };
    let mut out = vec![
        vec![label("Mode"), (fx0, x1, s.mode.label().into(), Style::DropBox, None, false)],
        value_row("Thickness", i, x0, fx0, x1, unit, field),
        vec![label("Offset"), (fx0, x1, number(s.offset), Style::PropBox { corners: 0 }, None, true)],
        cb("", s.use_even_offset, "Even Thickness", Some(Action::ToggleFlag(i, crate::mod_checkbox::Flag::SolidifyEven))),
        cb("Rim", s.use_rim, "Fill", None),
        cb("", s.use_rim_only, "Only Rim", None),
        vec![],
        vec![
            label("Vertex Group"),
            (fx0, x1 - unit, s.vertex_group.clone(), Style::Field, None, false),
            (x1 - unit + 1, x1, "\u{2194}".into(), Style::Button, None, true),
        ],
        vec![label("Factor"), (fx0, x1, number(s.thickness_vertex_group), Style::PropBox { corners: 0 }, None, true)],
    ];
    for title in ["Normals", "Materials", "Edge Data", "Thickness Clamp", "Output Vertex Groups"] {
        out.push(header(title, None, false, x0, x1, unit));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(r: &[Part]) -> Vec<&str> {
        r.iter().map(|p| p.2.as_str()).filter(|t| !t.is_empty()).collect()
    }

    #[test]
    fn simple_mode_rows_follow_panel_draw() {
        let r = rows(&settings(0.01, -1.0, false), 2, 0, 299, 20, ("Thickness: 0.01 m", false));
        assert_eq!(text(&r[0]), ["Mode", "Simple"]);
        assert_eq!(text(&r[1])[..2], ["Thickness", "0.01 m"]);
        assert_eq!(r[1][1].4, Some(Action::EditValue(2)));
        assert_eq!(text(&r[2]), ["Offset", "-1"]);
        assert_eq!(text(&r[3]), ["Even Thickness"]);
        assert_eq!(text(&r[4]), ["Rim", "\u{2713}", "Fill"]);
        assert_eq!(text(&r[5]), ["Only Rim"]);
        assert!(r[6].is_empty());
        assert_eq!(text(&r[7]), ["Vertex Group", "\u{2194}"]);
        assert_eq!(text(&r[8]), ["Factor", "0"]);
        let subs: Vec<_> = r[9..].iter().map(|r| r.last().unwrap().2.as_str()).collect();
        assert_eq!(subs, ["Normals", "Materials", "Edge Data", "Thickness Clamp", "Output Vertex Groups"]);
    }

    #[test]
    fn even_thickness_checkbox_follows_the_modifier() {
        let r = rows(&settings(0.2, 0.0, true), 0, 0, 299, 20, ("3|", true));
        assert_eq!(r[3][0].2, "\u{2713}");
        assert_eq!(r[3][0].4, Some(Action::ToggleFlag(0, crate::mod_checkbox::Flag::SolidifyEven)));
        assert_eq!((r[1].len(), r[1][1].3), (2, Style::Editing));
    }
}
