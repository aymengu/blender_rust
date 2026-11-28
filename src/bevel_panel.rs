//! Body of the Bevel modifier panel in the Modifiers tab (`panel_draw`, MOD_bevel.cc:308): the Affect row drawn
//! expanded before `use_property_split`, Width Type, Amount (the editable main value), Segments, a separator, Limit
//! Method and its Angle row, then the closed Profile, Geometry and Shading subpanel headers (`panel_register`,
//! MOD_bevel.cc:443). Values from `Modifier::Bevel` (width, segments) over the `BevelSettings` defaults (Edges,
//! Offset, Angle 30 degrees).
//! Deviations: only Amount is editable; Affect, the dropdowns and the subpanels do not react to clicks yet; inactive
//! rows are not greyed.

use crate::array_panel::{header, value_row};
use crate::bevel_settings::{Affect, BevelSettings, LimitMethod};
use crate::mirror_panel::Part;
use crate::modifier_panel::Style;

/// `BevelSettings` of a `Modifier::Bevel`.
pub fn settings(width: f32, segments: u32) -> BevelSettings {
    BevelSettings { width, segments: segments as i32, ..BevelSettings::default() }
}

/// Rows of the body of modifier `i`; an empty row is a separator.
pub fn rows(s: &BevelSettings, i: usize, x0: i32, x1: i32, unit: i32, field: (&str, bool)) -> Vec<Vec<Part>> {
    let fx0 = x0 + ((x1 - x0) as f32 * 0.4).round() as i32;
    let label = |t: &str| (x0, fx0 - 1, t.to_string(), Style::PropLabel, None, false);
    let n = Affect::ALL.len() as i32;
    let affect = Affect::ALL
        .iter()
        .enumerate()
        .map(|(k, a)| {
            let k = k as i32;
            let (xa, xb) = (x0 + (x1 - x0 + 1) * k / n, x0 + (x1 - x0 + 1) * (k + 1) / n - 1);
            (xa, xb, a.label().to_string(), if *a == s.affect { Style::Selected } else { Style::Button }, None, true)
        })
        .collect();
    let mut out = vec![
        affect,
        vec![label("Width Type"), (fx0, x1, s.width_type.label().into(), Style::DropBox, None, false)],
        value_row("Amount", i, x0, fx0, x1, unit, field),
        vec![label("Segments"), (fx0, x1, s.segments.to_string(), Style::PropBox { corners: 0 }, None, true)],
        vec![],
        vec![label("Limit Method"), (fx0, x1, s.limit_method.label().into(), Style::DropBox, None, false)],
    ];
    if s.limit_method == LimitMethod::Angle {
        let deg = format!("{}\u{b0}", s.angle_limit.to_degrees().round() as i32);
        out.push(vec![label("Angle"), (fx0, x1, deg, Style::PropBox { corners: 0 }, None, true)]);
    }
    for title in ["Profile", "Geometry", "Shading"] {
        out.push(header(title, None, false, x0, x1, unit));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modifier_panel::Action;

    #[test]
    fn default_rows_follow_panel_draw() {
        let r = rows(&settings(0.1, 3), 1, 0, 299, 20, ("Width: 0.1 m", false));
        assert_eq!(r[0].iter().map(|p| (p.2.as_str(), p.3)).collect::<Vec<_>>(), [("Vertices", Style::Button), ("Edges", Style::Selected)]);
        assert_eq!((r[0][0].0, r[0][1].1), (0, 299), "Affect spans the row: it is drawn before use_property_split");
        assert_eq!((r[1][0].2.as_str(), r[1][1].2.as_str()), ("Width Type", "Offset"));
        assert_eq!((r[2][0].2.as_str(), r[2][1].2.as_str(), r[2][1].4), ("Amount", "0.1 m", Some(Action::EditValue(1))));
        assert_eq!(r[3][1].2, "3");
        assert!(r[4].is_empty());
        assert_eq!((r[5][1].2.as_str(), r[6][0].2.as_str(), r[6][1].2.as_str()), ("Angle", "Angle", "30\u{b0}"));
        let subs: Vec<_> = r[7..].iter().map(|r| r.last().unwrap().2.as_str()).collect();
        assert_eq!(subs, ["Profile", "Geometry", "Shading"]);
    }

    #[test]
    fn no_limit_drops_the_angle_row() {
        let s = BevelSettings { limit_method: LimitMethod::None, ..settings(0.1, 1) };
        let r = rows(&s, 0, 0, 299, 20, ("Width: 0.1 m", false));
        assert_eq!(r.len(), 6 + 3);
    }
}
