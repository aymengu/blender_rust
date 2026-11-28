//! Body of `OBJECT_PT_lineart` (properties_object.py:341): Usage, then the Override Crease and Intersection Priority
//! rows, each a `text=""` checkbox and a value greyed while the checkbox is off. Defaults of `ObjectLineArt`
//! (DNA_object_types.h:399): usage INHERIT, no flags, `crease_threshold` 140 degrees, `intersection_priority` 0.
//! Labels from `prop_feature_line_usage_items` (rna_object.cc:2833).
//! Deviations: the settings are not stored per object, the panel is not hidden for objects without geometry (`poll`).

use crate::object_tab_relations::{Kind, Row};

/// `usage` labels in RNA order.
pub const USAGE: [&str; 7] =
    ["Inherit", "Include", "Occlusion Only", "Exclude", "Intersection Only", "No Intersection", "Force Intersection"];

/// `ObjectLineArt` with its DNA defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineArt {
    pub usage: usize,
    pub use_crease_override: bool,
    /// Radians.
    pub crease_threshold: f32,
    pub use_intersection_priority_override: bool,
    pub intersection_priority: u8,
}

impl Default for LineArt {
    fn default() -> Self {
        LineArt { usage: 0, use_crease_override: false, crease_threshold: 140f32.to_radians(), use_intersection_priority_override: false, intersection_priority: 0 }
    }
}

fn check(on: bool) -> &'static str {
    if on { "\u{2713}" } else { "" }
}

pub fn rows(l: &LineArt) -> Vec<Vec<Row>> {
    let deg = format!("{}\u{b0}", l.crease_threshold.to_degrees().round() as i32);
    vec![vec![
        Row { label: "Usage", value: USAGE[l.usage].into(), kind: Kind::Enum, active: true, caption: "" },
        Row { label: "Override Crease", value: deg, kind: Kind::ToggleField, active: l.use_crease_override, caption: check(l.use_crease_override) },
        Row {
            label: "Intersection Priority",
            value: l.intersection_priority.to_string(),
            kind: Kind::ToggleField,
            active: l.use_intersection_priority_override,
            caption: check(l.use_intersection_priority_override),
        },
    ]]
}

pub fn groups() -> Vec<Vec<Row>> {
    rows(&LineArt::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modifier_panel::Style;
    use crate::userdef::UserDef;

    #[test]
    fn defaults_follow_dna() {
        let g = groups();
        assert_eq!(g[0].iter().map(|r| r.value.as_str()).collect::<Vec<_>>(), ["Inherit", "140\u{b0}", "0"]);
        assert!(!g[0][1].active && !g[0][2].active && g[0][1].caption.is_empty());
        let on = rows(&LineArt { use_crease_override: true, ..LineArt::default() });
        assert!(on[0][1].active && on[0][1].caption == "\u{2713}");
    }

    #[test]
    fn toggle_field_rows_draw_checkbox_then_value() {
        let user = UserDef::from_window_scale(1.0);
        let w = crate::object_tab_relations::widgets(&user, &groups(), 40, 340, 700);
        assert_eq!(w.len(), 2 + 3 + 3);
        let (cb, val) = (&w[3], &w[4]);
        assert_eq!((cb.style, val.style, val.label.as_str()), (Style::Field, Style::PropBox { corners: 0 }, "140\u{b0}"));
        assert!(val.rect.xmin > cb.rect.xmax && val.rect.xmax == 340 && cb.rect.ymax == val.rect.ymax);
    }
}
