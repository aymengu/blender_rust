//! Preferences editor navigation: `rna_enum_preference_section_items` (rna_userdef.cc),
//! plus header/menu logic of `USERPREF_HT_header` and `USERPREF_MT_save_load` (space_userpref.py).
#![allow(dead_code)]

/// `eUserPref_Section` values from DNA_userdef_types.h.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Section {
    Interface = 0,
    Editing = 1,
    SaveLoad = 2,
    System = 3,
    Theme = 4,
    Input = 5,
    Addons = 6,
    Light = 7,
    Keymap = 8,
    Viewport = 12,
    Animation = 13,
    Navigation = 14,
    FilePaths = 15,
    Experimental = 16,
    Extensions = 17,
    DeveloperTools = 18,
    Assets = 19,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavItem {
    Tab { section: Section, id: &'static str, label: &'static str, tooltip: &'static str },
    Separator,
}

use NavItem::{Separator, Tab};
use Section::*;

const fn tab(section: Section, id: &'static str, label: &'static str) -> NavItem {
    Tab { section, id, label, tooltip: "" }
}

/// Items in the exact order of `rna_enum_preference_section_items` (workspace entries are
/// compiled out by `#if 0` in Blender).
pub const NAV_ITEMS: &[NavItem] = &[
    tab(Interface, "INTERFACE", "Interface"),
    tab(Viewport, "VIEWPORT", "Viewport"),
    tab(Light, "LIGHTS", "Lights"),
    tab(Editing, "EDITING", "Editing"),
    tab(Animation, "ANIMATION", "Animation"),
    Separator,
    Tab {
        section: Extensions,
        id: "EXTENSIONS",
        label: "Get Extensions",
        tooltip: "Browse, install and manage extensions from remote and local repositories",
    },
    Separator,
    Tab { section: Addons, id: "ADDONS", label: "Add-ons", tooltip: "Manage add-ons installed via Extensions" },
    Tab {
        section: Assets,
        id: "ASSETS",
        label: "Asset Libraries",
        tooltip: "Manage remote, local, and extension asset libraries",
    },
    Tab { section: Theme, id: "THEMES", label: "Themes", tooltip: "Edit and save themes installed via Extensions" },
    Separator,
    tab(Input, "INPUT", "Input"),
    tab(Navigation, "NAVIGATION", "Navigation"),
    tab(Keymap, "KEYMAP", "Keymap"),
    Separator,
    tab(System, "SYSTEM", "System"),
    tab(SaveLoad, "SAVE_LOAD", "Save & Load"),
    tab(FilePaths, "FILE_PATHS", "File Paths"),
    Separator,
    tab(DeveloperTools, "DEVELOPER_TOOLS", "Developer Tools"),
    tab(Experimental, "EXPERIMENTAL", "Experimental"),
];

/// Tabs only (separators removed), in display order.
pub fn tabs() -> impl Iterator<Item = (Section, &'static str, &'static str)> {
    NAV_ITEMS.iter().filter_map(|i| match i {
        Tab { section, id, label, .. } => Some((*section, *id, *label)),
        Separator => None,
    })
}

pub fn section_from_id(id: &str) -> Option<Section> {
    tabs().find(|t| t.1 == id).map(|t| t.0)
}

/// `USERPREF_HT_header.draw_buttons`: label of the save button, or `None` when it is hidden
/// (auto-save is on and saving on exit is not skipped).
pub fn save_button_label(use_preferences_save: bool, skip_save_on_exit: bool, is_dirty: bool) -> Option<String> {
    if use_preferences_save && !skip_save_on_exit {
        return None;
    }
    Some(format!("{}Save Preferences", if is_dirty { "* " } else { "" }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub operator: &'static str,
    pub active: bool,
}

/// `USERPREF_MT_save_load` entries after the auto-save checkbox (which is `active` unless
/// `skip_save_on_exit`). `app_template_name` is the display name of the active app template.
pub fn save_load_menu(
    use_preferences_save: bool,
    is_dirty: bool,
    factory_startup: bool,
    app_template_name: Option<&str>,
) -> Vec<MenuItem> {
    let mut v = Vec::new();
    let item = |label: String, operator, active| MenuItem { label, operator, active };
    if use_preferences_save {
        v.push(item("Save Preferences".into(), "wm.save_userpref", true));
    }
    v.push(item("Revert to Saved Preferences".into(), "wm.read_userpref", is_dirty || factory_startup));
    match app_template_name {
        Some(name) => {
            v.push(item("Load Factory Blender Preferences".into(), "wm.read_factory_userpref", true));
            v.push(item(format!("Load Factory {name} Preferences"), "wm.read_factory_userpref", true));
        }
        None => v.push(item("Load Factory Preferences".into(), "wm.read_factory_userpref", true)),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_order_matches_blender() {
        let ids: Vec<_> = tabs().map(|t| t.1).collect();
        assert_eq!(
            ids,
            vec![
                "INTERFACE", "VIEWPORT", "LIGHTS", "EDITING", "ANIMATION", "EXTENSIONS", "ADDONS", "ASSETS",
                "THEMES", "INPUT", "NAVIGATION", "KEYMAP", "SYSTEM", "SAVE_LOAD", "FILE_PATHS",
                "DEVELOPER_TOOLS", "EXPERIMENTAL"
            ]
        );
    }

    #[test]
    fn separators_group_the_tabs() {
        let groups: Vec<usize> = NAV_ITEMS
            .split(|i| *i == Separator)
            .map(|g| g.len())
            .collect();
        assert_eq!(groups, vec![5, 1, 3, 3, 3, 2]);
    }

    #[test]
    fn labels_and_values() {
        assert_eq!(section_from_id("SAVE_LOAD"), Some(Section::SaveLoad));
        assert_eq!(Section::Viewport as i32, 12);
        assert_eq!(Section::Theme as i32, 4);
        assert_eq!(section_from_id("NOPE"), None);
        let t = tabs().find(|t| t.1 == "EXTENSIONS").unwrap();
        assert_eq!(t.2, "Get Extensions");
        assert!(tabs().any(|t| t.2 == "Save & Load"));
    }

    #[test]
    fn header_save_button() {
        assert_eq!(save_button_label(true, false, true), None);
        assert_eq!(save_button_label(false, false, false).as_deref(), Some("Save Preferences"));
        assert_eq!(save_button_label(false, false, true).as_deref(), Some("* Save Preferences"));
        assert_eq!(save_button_label(true, true, true).as_deref(), Some("* Save Preferences"));
    }

    #[test]
    fn save_load_menu_entries() {
        let m = save_load_menu(true, false, false, None);
        let labels: Vec<_> = m.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, vec!["Save Preferences", "Revert to Saved Preferences", "Load Factory Preferences"]);
        assert!(!m[1].active);
        let m = save_load_menu(false, true, false, Some("Video Editing"));
        let labels: Vec<_> = m.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Revert to Saved Preferences",
                "Load Factory Blender Preferences",
                "Load Factory Video Editing Preferences"
            ]
        );
        assert!(m[0].active);
        assert!(save_load_menu(false, false, true, None)[0].active);
    }
}
