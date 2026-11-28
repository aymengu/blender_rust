//! Body of the Array modifier panel in the Modifiers tab (`panel_draw` and subpanels, MOD_array.cc:901-1068): Fit
//! Type, then Count or Length with `use_property_split`, then the subpanel headers in registration order. Array's
//! `init_data` opens the root and the first subpanel (`UI_PANEL_DATA_EXPAND_ROOT | UI_SUBPANEL_DATA_EXPAND_1`,
//! MOD_array.cc:61), so Relative Offset shows its Factor X / Y / Z rows and the other subpanels are closed.
//! Values come from `Modifier::Array`: Fit Length when `fit > 0`; the Constant Offset and Merge checkboxes are on
//! when their stored value is non zero (the Rust modifier keeps no separate flags, see `array_settings`).
//! Deviations: subpanels cannot be opened or toggled yet; Object Offset is always off; inactive rows are not greyed.

use crate::mirror_panel::Part;
use crate::modifier_panel::{number, Action, Style};
use crate::mesh::V3;

/// What the body shows of one Array modifier.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    pub fit_length: bool,
    pub relative: V3,
    pub constant_on: bool,
    pub merge_on: bool,
}

/// Subpanel headers after Relative Offset: title and whether a header checkbox is drawn (with its state).
fn closed_subpanels(v: &Values) -> [(&'static str, Option<bool>); 5] {
    [
        ("Constant Offset", Some(v.constant_on)),
        ("Object Offset", Some(false)),
        ("Merge", Some(v.merge_on)),
        ("UVs", None),
        ("Caps", None),
    ]
}

pub fn check(on: bool) -> String {
    if on { "\u{2713}".into() } else { String::new() }
}

/// A subpanel header: disclosure triangle, optional checkbox, title.
pub fn header(title: &str, checkbox: Option<bool>, open: bool, x0: i32, x1: i32, unit: i32) -> Vec<Part> {
    let tri = if open { Style::DisclosureOpen } else { Style::DisclosureClosed };
    let mut r = vec![(x0, x0 + unit - 1, String::new(), tri, None, true)];
    let mut tx = x0 + unit;
    if let Some(on) = checkbox {
        r.push((tx, tx + unit - 1, check(on), Style::Field, None, true));
        tx += unit + unit / 4;
    }
    r.push((tx, x1, title.to_string(), Style::Title, None, false));
    r
}

/// The split row of the modifier's main value (`Modifier::main_value`): its label, then the number field with
/// `<` / `>` (`Action::EditValue`, `Decrease`, `Increase`), or the text being typed over the whole value column.
/// `field` is the field text (`Label: value`, the label is dropped) and whether it is being typed into.
pub fn value_row(name: &str, i: usize, x0: i32, fx0: i32, x1: i32, unit: i32, field: (&str, bool)) -> Vec<Part> {
    let label = (x0, fx0 - 1, name.to_string(), Style::PropLabel, None, false);
    let (text, editing) = field;
    if editing {
        return vec![label, (fx0, x1, text.to_string(), Style::Editing, Some(Action::EditValue(i)), false)];
    }
    let value = text.split_once(": ").map_or(text, |(_, v)| v);
    vec![
        label,
        (fx0 + unit, x1 - unit, value.to_string(), Style::NumField, Some(Action::EditValue(i)), true),
        (fx0, fx0 + unit - 1, "<".into(), Style::NumArrowL, Some(Action::Decrease(i)), true),
        (x1 - unit + 1, x1, ">".into(), Style::NumArrowR, Some(Action::Increase(i)), true),
    ]
}

/// Rows of the body of modifier `i`. `field` is the main value text and whether it is being typed into.
pub fn rows(v: &Values, i: usize, x0: i32, x1: i32, unit: i32, field: (&str, bool)) -> Vec<Vec<Part>> {
    let fx0 = x0 + ((x1 - x0) as f32 * 0.4).round() as i32;
    let label = |t: &str| (x0, fx0 - 1, t.to_string(), Style::PropLabel, None, false);
    let (fit, name) = if v.fit_length { ("Fit Length", "Length") } else { ("Fixed Count", "Count") };
    let count = value_row(name, i, x0, fx0, x1, unit, field);
    let mut out = vec![vec![label("Fit Type"), (fx0, x1, fit.into(), Style::DropBox, None, false)], count, vec![]];
    out.push(header("Relative Offset", Some(true), true, x0, x1, unit));
    for (k, axis) in ["Factor X", "Y", "Z"].iter().enumerate() {
        out.push(vec![label(axis), (fx0, x1, number(v.relative[k]), Style::PropBox { corners: 0 }, None, true)]);
    }
    for (title, cb) in closed_subpanels(v) {
        out.push(header(title, cb, false, x0, x1, unit));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values { fit_length: false, relative: [1.0, 0.0, 0.0], constant_on: false, merge_on: false }
    }

    #[test]
    fn fixed_count_rows_then_open_relative_offset() {
        let r = rows(&values(), 0, 0, 299, 20, ("Count: 2", false));
        assert_eq!((r[0][1].2.as_str(), r[1][0].2.as_str(), r[1][1].2.as_str()), ("Fixed Count", "Count", "2"));
        assert!(r[2].is_empty());
        assert_eq!(r[3].last().unwrap().2, "Relative Offset");
        assert_eq!(r[3][0].3, Style::DisclosureOpen);
        assert_eq!(r[4..7].iter().map(|r| r[1].2.as_str()).collect::<Vec<_>>(), ["1", "0", "0"]);
        let titles: Vec<_> = r[7..].iter().map(|r| r.last().unwrap().2.as_str()).collect();
        assert_eq!(titles, ["Constant Offset", "Object Offset", "Merge", "UVs", "Caps"]);
        assert!(r[7..].iter().all(|r| r[0].3 == Style::DisclosureClosed));
        assert_eq!(r[10].len(), 2, "UVs has no header checkbox");
    }

    #[test]
    fn count_field_keeps_its_actions_and_editing_spans_the_column() {
        let r = rows(&values(), 4, 0, 299, 20, ("Count: 2", false));
        assert_eq!(r[1].iter().filter_map(|p| p.4).collect::<Vec<_>>(), [Action::EditValue(4), Action::Decrease(4), Action::Increase(4)]);
        let e = rows(&Values { fit_length: true, ..values() }, 4, 0, 299, 20, ("3|", true));
        assert_eq!((e[0][1].2.as_str(), e[1][0].2.as_str()), ("Fit Length", "Length"));
        assert_eq!((e[1].len(), e[1][1].3, e[1][1].0, e[1][1].1), (2, Style::Editing, 120, 299));
    }
}
