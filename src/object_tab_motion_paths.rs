//! Body of `OBJECT_PT_motion_paths` (properties_object.py:374) = `MotionPathButtonsPanel.draw_settings`
//! (properties_animviz.py:15) with the defaults of `animviz::settings_init` (anim_visualization.cc:31):
//! `path_type` RANGE ("In Range"), `path_range` SCENE ("Scene Frame Range", enum values DNA_action_types.h:111-122),
//! `path_sf` 1, `path_ef` 250, `path_step` 1; no path is cached, so the "Nothing to show yet..." column is drawn.
//! Labels from rna_animviz.cc (`rna_enum_motionpath_display_type_items`, `rna_enum_motionpath_range_items`).
//! Deviations: the "Around Frame" rows, the Display sub-panel and the X (clear) buttons are not drawn; the settings
//! are the Blender defaults, not stored per object.

use crate::object_tab_relations::{Kind, Row};

fn row(label: &'static str, value: &str, kind: Kind, active: bool, caption: &'static str) -> Row {
    Row { label, value: value.into(), kind, active, caption }
}

/// `draw_settings` for `type == RANGE`, `range == SCENE`, `mpath == None`.
pub fn groups() -> Vec<Vec<Row>> {
    let manual = false;
    vec![
        vec![row("Type", "In Range", Kind::Enum, true, ""), row("Calculation Range", "Scene Frame Range", Kind::Enum, true, "")],
        vec![
            row("Frame Range Start", "1", Kind::Number, manual, ""),
            row("End", "250", Kind::Number, manual, ""),
            row("Step", "1", Kind::Number, true, ""),
            row("", "", Kind::Toggle, true, "Bake to Active Camera"),
        ],
        vec![
            row("Nothing to show yet...", "", Kind::Label, true, ""),
            row("Calculate...", "", Kind::Button, true, ""),
            row("Update All Paths", "", Kind::Button, true, ""),
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_animviz_settings_init() {
        let g = groups();
        assert_eq!(g.iter().map(Vec::len).collect::<Vec<_>>(), [2, 4, 3]);
        assert_eq!((g[0][0].value.as_str(), g[0][1].value.as_str()), ("In Range", "Scene Frame Range"));
        assert_eq!((g[1][0].value.as_str(), g[1][1].value.as_str(), g[1][2].value.as_str()), ("1", "250", "1"));
    }

    #[test]
    fn start_and_end_are_greyed_unless_the_range_is_manual() {
        let g = groups();
        assert!(!g[1][0].active && !g[1][1].active && g[1][2].active);
        assert_eq!(g[1][3].caption, "Bake to Active Camera");
        assert_eq!(g[2][0].kind, Kind::Label);
    }
}
