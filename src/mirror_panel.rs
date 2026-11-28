//! Body of the Mirror modifier panel (`panel_draw`, MOD_mirror.cc:128) in the Modifiers tab: with
//! `use_property_split` the Axis, Bisect and Flip rows of X / Y / Z toggles (`ITEM_R_TOGGLE`), a separator, Mirror
//! Object, Clipping, Merge (checkbox then `merge_threshold`) and Bisect Distance. Flip and Bisect Distance are
//! greyed without a bisect axis, the merge distance while Merge is off (`active_set`).
//! Deviations: only `use_axis` and the Merge checkbox are stored on the modifier and clickable; bisect, flip, clipping
//! and the mirror object show their `MirrorSettings` defaults; inactive rows are not drawn greyed; the Data subpanel
//! is not drawn.

use crate::mirror_settings::MirrorSettings;
use crate::modifier_panel::{number, Action, Style};

/// One widget of a row: x range, label, style, action, centred text.
pub type Part = (i32, i32, String, Style, Option<Action>, bool);

/// Rows of the body of modifier `i` between `x0` and `x1`; an empty row is `col.separator()`.
pub fn rows(s: &MirrorSettings, i: usize, x0: i32, x1: i32, unit: i32) -> Vec<Vec<Part>> {
    let fx0 = x0 + ((x1 - x0) as f32 * 0.4).round() as i32;
    let label = |t: &str| (x0, fx0 - 1, t.to_string(), Style::PropLabel, None, false);
    let xyz = |t: &str, on: [bool; 3], click: bool| {
        let mut r = vec![label(t)];
        for k in 0..3 {
            let xa = fx0 + (x1 - fx0 + 1) * k as i32 / 3;
            let xb = fx0 + (x1 - fx0 + 1) * (k as i32 + 1) / 3 - 1;
            let style = if on[k] { Style::Selected } else { Style::Button };
            r.push((xa, xb, ["X", "Y", "Z"][k].to_string(), style, click.then_some(Action::ToggleAxis(i, k)), true));
        }
        r
    };
    let check = |on: bool| if on { "\u{2713}".to_string() } else { String::new() };
    let dist = |v: f32| format!("{} m", number(v));
    let cb = (fx0, fx0 + unit - 1);
    vec![
        xyz("Axis", s.use_axis, true),
        xyz("Bisect", s.use_bisect_axis, false),
        xyz("Flip", s.use_bisect_flip_axis, false),
        vec![],
        vec![label("Mirror Object"), (fx0, x1, String::new(), Style::Field, None, false)],
        vec![(cb.0, cb.1, check(s.use_clip), Style::Field, None, true), (cb.1 + 1 + unit / 4, x1, "Clipping".into(), Style::Title, None, false)],
        vec![
            label("Merge"),
            (cb.0, cb.1, check(s.use_mirror_merge), Style::Field, Some(Action::ToggleFlag(i, crate::mod_checkbox::Flag::MirrorMerge)), true),
            (cb.1 + 1 + unit / 4, x1, dist(s.merge_threshold), Style::PropBox { corners: 0 }, None, true),
        ],
        vec![label("Bisect Distance"), (fx0, x1, dist(s.bisect_threshold), Style::PropBox { corners: 0 }, None, true)],
    ]
}

/// `MirrorSettings` of a `Modifier::Mirror`: its axes, merge flag and distance over the DNA defaults.
pub fn settings(axes: [bool; 3], merge: bool, threshold: f32) -> MirrorSettings {
    MirrorSettings { use_axis: axes, use_mirror_merge: merge, merge_threshold: threshold, ..MirrorSettings::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_panel_draw_order() {
        let r = rows(&MirrorSettings::default(), 0, 0, 299, 20);
        let first: Vec<&str> = r.iter().map(|r| r.first().map_or("", |p| p.2.as_str())).collect();
        assert_eq!(first, ["Axis", "Bisect", "Flip", "", "Mirror Object", "", "Merge", "Bisect Distance"]);
        assert_eq!(r[5][1].2, "Clipping");
        assert_eq!(r[6][2].2, "0.001 m");
        assert_eq!(r[6][1].2, "\u{2713}");
    }

    #[test]
    fn only_axis_toggles_click_and_x_is_on_by_default() {
        let r = rows(&settings([true, false, true], true, 0.001), 3, 0, 299, 20);
        assert_eq!(r[0].iter().skip(1).map(|p| p.3).collect::<Vec<_>>(), [Style::Selected, Style::Button, Style::Selected]);
        assert_eq!(r[0][3].4, Some(Action::ToggleAxis(3, 2)));
        assert_eq!(r[6][1].4, Some(Action::ToggleFlag(3, crate::mod_checkbox::Flag::MirrorMerge)));
        assert!(r.iter().skip(1).flatten().filter(|p| p.4.is_some()).count() == 1);
        assert_eq!((r[0][1].0, r[0][3].1), (120, 299));
        assert!(r[0].windows(2).skip(1).all(|p| p[1].0 == p[0].1 + 1));
    }
}
