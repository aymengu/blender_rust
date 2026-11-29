//! Preferences > Viewport panels: `USERPREF_PT_viewport_*` (space_userpref.py) as ordered rows.
#![allow(dead_code)]
use crate::prefs_interface::{p, pif, pl, Item, Item::{Heading, Separator}, Panel};

pub const PANELS: &[Panel] = &[
    Panel {
        id: "USERPREF_PT_viewport_display",
        label: "Display",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            Heading("Text Info Overlay"),
            pl("view", "show_object_info", "Object Info"),
            pl("view", "show_view_name", "View Name"),
            Heading("Playback Frame Rate (FPS)"),
            pl("view", "show_playback_fps", ""),
            pl("view", "playback_fps_samples", "Samples"),
            Separator,
            p("view", "gizmo_size"),
            p("view", "lookdev_sphere_size"),
            Separator,
            pl("view", "mini_axis_type", "3D Viewport Axes"),
            pif("view", "mini_axis_size", "Size", ("mini_axis_type", "MINIMAL")),
            pif("view", "mini_axis_brightness", "Brightness", ("mini_axis_type", "MINIMAL")),
            pif("view", "gizmo_size_navigate_v3d", "Size", ("mini_axis_type", "GIZMO")),
            Separator,
            Heading("Fresnel"),
            p("view", "use_fresnel_edit"),
        ],
    },
    Panel {
        id: "USERPREF_PT_viewport_quality",
        label: "Quality",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            p("system", "viewport_aa"),
            Heading("Smooth Wires"),
            pl("system", "use_overlay_smooth_wire", "Overlay"),
            pl("system", "use_edit_mode_smooth_wire", "Edit Mode"),
            Heading("Shadows"),
            pl("system", "use_rt_shadows", "Hardware Raytracing"),
        ],
    },
    Panel {
        id: "USERPREF_PT_viewport_textures",
        label: "Textures",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            pl("system", "gl_texture_limit", "Limit Size"),
            p("system", "anisotropic_filter"),
            p("system", "gl_clip_alpha"),
        ],
    },
    Panel {
        id: "USERPREF_PT_viewport_subdivision",
        label: "Subdivision",
        parent: None,
        default_closed: true,
        header_prop: None,
        items: &[p("system", "use_gpu_subdivision")],
    },
];

/// Property names of the rows drawn for a panel, given the current `mini_axis_type` value.
pub fn visible_props(panel: &Panel, mini_axis_type: &str) -> Vec<&'static str> {
    panel
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Prop { prop, .. } => Some(*prop),
            Item::PropIf { prop, when, .. } if when.1 == mini_axis_type => Some(*prop),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_order_labels_closed() {
        let got: Vec<_> = PANELS.iter().map(|p| (p.label, p.default_closed)).collect();
        assert_eq!(got, [("Display", false), ("Quality", false), ("Textures", false), ("Subdivision", true)]);
    }

    #[test]
    fn display_rows_follow_mini_axis_type() {
        let d = &PANELS[0];
        let minimal = visible_props(d, "MINIMAL");
        assert_eq!(
            minimal,
            ["show_object_info", "show_view_name", "show_playback_fps", "playback_fps_samples", "gizmo_size",
             "lookdev_sphere_size", "mini_axis_type", "mini_axis_size", "mini_axis_brightness", "use_fresnel_edit"]
        );
        let gizmo = visible_props(d, "GIZMO");
        assert!(gizmo.contains(&"gizmo_size_navigate_v3d") && !gizmo.contains(&"mini_axis_size"));
        let none = visible_props(d, "NONE");
        assert_eq!(none.len(), 8);
    }

    #[test]
    fn quality_textures_subdivision_rows() {
        assert_eq!(
            visible_props(&PANELS[1], ""),
            ["viewport_aa", "use_overlay_smooth_wire", "use_edit_mode_smooth_wire", "use_rt_shadows"]
        );
        assert_eq!(visible_props(&PANELS[2], ""), ["gl_texture_limit", "anisotropic_filter", "gl_clip_alpha"]);
        assert_eq!(visible_props(&PANELS[3], ""), ["use_gpu_subdivision"]);
    }

    #[test]
    fn explicit_labels() {
        let label = |pi: usize, prop: &str| {
            PANELS[pi].items.iter().find_map(|i| match i {
                Item::Prop { prop: q, label, .. } | Item::PropIf { prop: q, label, .. } if *q == prop => Some(*label),
                _ => None,
            })
        };
        assert_eq!(label(0, "mini_axis_type"), Some(Some("3D Viewport Axes")));
        assert_eq!(label(0, "gizmo_size"), Some(None));
        assert_eq!(label(2, "gl_texture_limit"), Some(Some("Limit Size")));
    }
}
