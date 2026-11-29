//! `object.mode_set` for Tab (blender_default.py:2228, Object Mode keymap, mode=EDIT toggle=True;
//! `ED_object_editmode_enter_ex` / `ED_object_editmode_exit_ex` in object_edit.cc). Edit Mode needs an active
//! mesh object; this port has no other editable object type.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ObjectMode {
    #[default]
    Object,
    Edit,
    Sculpt,
    /// GPU-driven adaptive subdivision of the active mesh (`src/infinimesh`); a mode beside Edit and Sculpt.
    Infinimesh,
}

/// The mode after pressing Tab: Edit Mode on an active mesh, back to Object Mode when already in it. Entering
/// from Sculpt Mode swaps modes like `mode_set_ex` (object_modes.cc:187). Without a mesh nothing changes.
pub fn toggle_edit(current: ObjectMode, active_is_mesh: bool) -> ObjectMode {
    match current {
        ObjectMode::Edit => ObjectMode::Object,
        _ if active_is_mesh => ObjectMode::Edit,
        other => other,
    }
}

/// Mode after Ctrl + Alt + Tab: Infinimesh Mode on an active mesh, back to Object Mode when already in it.
pub fn toggle_infinimesh(current: ObjectMode, active_is_mesh: bool) -> ObjectMode {
    match current {
        ObjectMode::Infinimesh => ObjectMode::Object,
        _ if active_is_mesh => ObjectMode::Infinimesh,
        other => other,
    }
}

/// Header label of the mode dropdown (`rna_object.cc` mode enum names).
pub fn label(mode: ObjectMode) -> &'static str {
    match mode {
        ObjectMode::Object => "Object Mode",
        ObjectMode::Edit => "Edit Mode",
        ObjectMode::Sculpt => "Sculpt Mode",
        ObjectMode::Infinimesh => "Infinimesh Mode",
    }
}

/// The mode the dropdown cycles to: Object, Edit, Sculpt, Infinimesh, Object. Every mode but Object needs an
/// active mesh (`ED_object_mode_compat_set`, object_modes.cc); without one the result is Object Mode.
pub fn cycle(current: ObjectMode, active_is_mesh: bool) -> ObjectMode {
    use ObjectMode::*;
    if !active_is_mesh {
        return Object;
    }
    match current {
        Object => Edit,
        Edit => Sculpt,
        Sculpt => Infinimesh,
        Infinimesh => Object,
    }
}

/// The mode shown for the flags of the session: the modes are exclusive (`mode_set_ex`), the most specific wins.
pub fn mode_of(edit: bool, sculpt: bool, infinimesh: bool) -> ObjectMode {
    if edit {
        ObjectMode::Edit
    } else if sculpt {
        ObjectMode::Sculpt
    } else if infinimesh {
        ObjectMode::Infinimesh
    } else {
        ObjectMode::Object
    }
}

/// Whether the mode survives when the active object stops being a mesh (it ends with it).
pub fn keep(mode: ObjectMode, active_is_mesh: bool) -> ObjectMode {
    if active_is_mesh { mode } else { ObjectMode::Object }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_toggles_between_object_and_edit_on_a_mesh() {
        assert_eq!(toggle_edit(ObjectMode::Object, true), ObjectMode::Edit);
        assert_eq!(toggle_edit(ObjectMode::Edit, true), ObjectMode::Object);
    }

    #[test]
    fn no_mesh_no_edit_mode_but_leaving_always_works() {
        assert_eq!(toggle_edit(ObjectMode::Object, false), ObjectMode::Object);
        assert_eq!(toggle_edit(ObjectMode::Edit, false), ObjectMode::Object);
    }

    #[test]
    fn sculpt_swaps_to_edit() {
        assert_eq!(toggle_edit(ObjectMode::Sculpt, true), ObjectMode::Edit);
        assert_eq!(toggle_edit(ObjectMode::Sculpt, false), ObjectMode::Sculpt);
    }

    #[test]
    fn cycle_visits_the_four_modes_and_needs_a_mesh() {
        use ObjectMode::*;
        let mut m = Object;
        let seen: Vec<_> = (0..4).map(|_| { m = cycle(m, true); m }).collect();
        assert_eq!(seen, [Edit, Sculpt, Infinimesh, Object]);
        assert_eq!(cycle(Sculpt, false), Object);
        assert_eq!(keep(Infinimesh, false), Object);
        assert_eq!(keep(Infinimesh, true), Infinimesh);
    }

    #[test]
    fn labels_and_exclusivity() {
        assert_eq!(label(ObjectMode::Infinimesh), "Infinimesh Mode");
        assert_eq!(mode_of(false, false, true), ObjectMode::Infinimesh);
        assert_eq!(mode_of(true, true, true), ObjectMode::Edit);
        assert_eq!(mode_of(false, true, true), ObjectMode::Sculpt);
        assert_eq!(mode_of(false, false, false), ObjectMode::Object);
        assert_eq!(toggle_edit(ObjectMode::Infinimesh, true), ObjectMode::Edit);
    }

    #[test]
    fn infinimesh_toggle_swaps_from_any_mode() {
        assert_eq!(toggle_infinimesh(ObjectMode::Object, true), ObjectMode::Infinimesh);
        assert_eq!(toggle_infinimesh(ObjectMode::Sculpt, true), ObjectMode::Infinimesh);
        assert_eq!(toggle_infinimesh(ObjectMode::Infinimesh, false), ObjectMode::Object);
        assert_eq!(toggle_infinimesh(ObjectMode::Edit, false), ObjectMode::Edit);
    }
}
