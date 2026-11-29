//! Preferences > Interface panels: `USERPREF_PT_interface_*` (space_userpref.py) as ordered rows.
//! `label: None` means the RNA default name is used (no `text=` in the Python).
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// `layout.column(heading=..)` start; following props belong to it.
    Heading(&'static str),
    /// `owner` is the RNA struct (view, prefs, system, style.*).
    Prop { owner: &'static str, prop: &'static str, label: Option<&'static str> },
    Separator,
    /// Row drawn only while `when.0 == when.1` (e.g. `view.mini_axis_type == 'MINIMAL'`).
    PropIf { owner: &'static str, prop: &'static str, label: Option<&'static str>, when: (&'static str, &'static str) },
}

#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub id: &'static str,
    pub label: &'static str,
    pub parent: Option<&'static str>,
    pub default_closed: bool,
    /// `draw_header` checkbox: (owner, prop).
    pub header_prop: Option<(&'static str, &'static str)>,
    pub items: &'static [Item],
}

pub(crate) const fn p(owner: &'static str, prop: &'static str) -> Item {
    Item::Prop { owner, prop, label: None }
}
pub(crate) const fn pif(
    owner: &'static str,
    prop: &'static str,
    label: &'static str,
    when: (&'static str, &'static str),
) -> Item {
    Item::PropIf { owner, prop, label: Some(label), when }
}
pub(crate) const fn pl(owner: &'static str, prop: &'static str, label: &'static str) -> Item {
    Item::Prop { owner, prop, label: Some(label) }
}
use Item::{Heading, Separator};

pub const PANELS: &[Panel] = &[
    Panel {
        id: "USERPREF_PT_interface_display",
        label: "Display",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            pl("view", "ui_scale", "Resolution Scale"),
            pl("view", "ui_line_width", "Line Width"),
            pl("view", "show_splash", "Splash Screen"),
            p("view", "show_developer_ui"),
            Separator,
            Heading("Tooltips"),
            pl("view", "show_tooltips", "User Tooltips"),
            p("view", "show_tooltips_python"),
            Separator,
            Heading("Search"),
            pl("prefs", "use_recent_searches", "Sort by Most Recent"),
            pl("prefs", "show_hidden_ids", "Show Hidden"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_text",
        label: "Text Rendering",
        parent: None,
        default_closed: true,
        header_prop: None,
        items: &[
            pl("view", "use_text_antialiasing", "Anti-Aliasing"),
            pl("view", "use_text_render_subpixelaa", "Subpixel Anti-Aliasing"),
            pl("view", "text_hinting", "Hinting"),
            p("view", "font_path_ui"),
            p("view", "font_path_ui_mono"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_text_style",
        label: "Font Style",
        parent: Some("USERPREF_PT_interface_text"),
        default_closed: false,
        header_prop: None,
        items: &[
            pl("style.panel_title", "points", "Panel Title Size"),
            pl("style.panel_title", "character_weight", "Weight"),
            Separator,
            pl("style.widget", "points", "Widget Size"),
            pl("style.widget", "character_weight", "Weight"),
            Separator,
            pl("style.tooltip", "points", "Tooltip Size"),
            pl("style.tooltip", "character_weight", "Weight"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_translation",
        label: "Language",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            p("view", "language"),
            Heading("Translate"),
            pl("view", "use_translate_tooltips", "Tooltips"),
            pl("view", "use_translate_interface", "Interface"),
            pl("view", "use_translate_reports", "Reports"),
            pl("view", "use_translate_new_dataname", "New Data"),
            p("view", "date_format"),
            pl("view", "time_format", "Time"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_accessibility",
        label: "Accessibility",
        parent: None,
        default_closed: true,
        header_prop: None,
        items: &[p("view", "use_reduce_motion")],
    },
    Panel {
        id: "USERPREF_PT_interface_editors",
        label: "Editors",
        parent: None,
        default_closed: false,
        header_prop: None,
        items: &[
            p("system", "use_region_overlap"),
            Heading("Show"),
            p("view", "show_area_handle"),
            pl("view", "show_number_arrows", "Numeric Input Arrows"),
            p("view", "show_navigate_ui"),
            p("view", "border_width"),
            p("view", "color_picker_type"),
            p("view", "header_align"),
            p("view", "factor_display_type"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_temporary_windows",
        label: "Temporary Editors",
        parent: Some("USERPREF_PT_interface_editors"),
        default_closed: true,
        header_prop: None,
        items: &[
            pl("view", "render_display_type", "Render In"),
            pl("view", "filebrowser_display_type", "File Browser"),
            pl("view", "preferences_display_type", "Preferences"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_statusbar",
        label: "Status Bar",
        parent: Some("USERPREF_PT_interface_editors"),
        default_closed: true,
        header_prop: None,
        items: &[
            Heading("Show"),
            pl("view", "show_statusbar_stats", "Scene Statistics"),
            pl("view", "show_statusbar_scene_duration", "Scene Duration"),
            pl("view", "show_statusbar_memory", "System Memory"),
            pl("view", "show_statusbar_vram", "Video Memory"),
            pl("view", "show_extensions_updates", "Extensions Updates"),
            pl("view", "show_statusbar_version", "Blender Version"),
        ],
    },
    Panel {
        id: "USERPREF_PT_interface_menus",
        label: "Menus",
        parent: None,
        default_closed: true,
        header_prop: None,
        items: &[p("view", "menu_close_leave")],
    },
    Panel {
        id: "USERPREF_PT_interface_menus_mouse_over",
        label: "Open on Mouse Over",
        parent: Some("USERPREF_PT_interface_menus"),
        default_closed: false,
        header_prop: Some(("view", "use_mouse_over_open")),
        items: &[pl("view", "open_toplevel_delay", "Top Level"), pl("view", "open_sublevel_delay", "Sub Level")],
    },
    Panel {
        id: "USERPREF_PT_interface_menus_pie",
        label: "Pie Menus",
        parent: Some("USERPREF_PT_interface_menus"),
        default_closed: false,
        header_prop: None,
        items: &[
            p("view", "pie_animation_timeout"),
            p("view", "pie_tap_timeout"),
            p("view", "pie_initial_timeout"),
            p("view", "pie_menu_radius"),
            p("view", "pie_menu_threshold"),
            p("view", "pie_menu_confirm"),
        ],
    },
];

pub fn panel(id: &str) -> Option<&'static Panel> {
    PANELS.iter().find(|p| p.id == id)
}

/// Top-level panels in draw order; children follow their parent (Blender draws sub-panels inside).
pub fn children(parent: &str) -> impl Iterator<Item = &'static Panel> + '_ {
    PANELS.iter().filter(move |p| p.parent == Some(parent))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(id: &str) -> Vec<(&'static str, Option<&'static str>)> {
        panel(id)
            .unwrap()
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Prop { prop, label, .. } => Some((*prop, *label)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn panel_order_and_labels() {
        let got: Vec<_> = PANELS.iter().map(|p| p.label).collect();
        assert_eq!(
            got,
            [
                "Display", "Text Rendering", "Font Style", "Language", "Accessibility", "Editors",
                "Temporary Editors", "Status Bar", "Menus", "Open on Mouse Over", "Pie Menus"
            ]
        );
    }

    #[test]
    fn sub_panel_parents() {
        let kids = |id| children(id).map(|p| p.label).collect::<Vec<_>>();
        assert_eq!(kids("USERPREF_PT_interface_text"), ["Font Style"]);
        assert_eq!(kids("USERPREF_PT_interface_editors"), ["Temporary Editors", "Status Bar"]);
        assert_eq!(kids("USERPREF_PT_interface_menus"), ["Open on Mouse Over", "Pie Menus"]);
        for p in PANELS {
            if let Some(par) = p.parent {
                assert!(panel(par).is_some(), "{}", p.id);
            }
        }
    }

    #[test]
    fn default_closed_flags() {
        let closed: Vec<_> = PANELS.iter().filter(|p| p.default_closed).map(|p| p.label).collect();
        assert_eq!(closed, ["Text Rendering", "Accessibility", "Temporary Editors", "Status Bar", "Menus"]);
    }

    #[test]
    fn display_rows() {
        let r = props("USERPREF_PT_interface_display");
        assert_eq!(r[0], ("ui_scale", Some("Resolution Scale")));
        assert_eq!(r[3], ("show_developer_ui", None));
        assert_eq!(r.len(), 8);
        assert_eq!(r[7], ("show_hidden_ids", Some("Show Hidden")));
    }

    #[test]
    fn statusbar_and_menus_rows() {
        let r = props("USERPREF_PT_interface_statusbar");
        assert_eq!(r.len(), 6);
        assert_eq!(r[5], ("show_statusbar_version", Some("Blender Version")));
        let m = panel("USERPREF_PT_interface_menus_mouse_over").unwrap();
        assert_eq!(m.header_prop, Some(("view", "use_mouse_over_open")));
        assert_eq!(props("USERPREF_PT_interface_menus_pie").len(), 6);
    }

    #[test]
    fn font_style_owners() {
        let owners: Vec<_> = panel("USERPREF_PT_interface_text_style")
            .unwrap()
            .items
            .iter()
            .filter_map(|i| if let Item::Prop { owner, .. } = i { Some(*owner) } else { None })
            .collect();
        assert_eq!(owners.len(), 6);
        assert_eq!(owners[0], "style.panel_title");
        assert_eq!(owners[5], "style.tooltip");
    }
}
