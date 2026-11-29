//! `object.mode_set` for Tab (blender_default.py:2228, Object Mode keymap, mode=EDIT toggle=True;
//! `ED_object_editmode_enter_ex` / `ED_object_editmode_exit_ex` in object_edit.cc). Edit Mode needs an active
//! mesh object; this port has no other editable object type.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ObjectMode {
    #[default]
    Object,
    Edit,
    Sculpt,
    /// Native Infinimesh mode (GPU adaptive subdivision, patch geometry); not in Blender, sits beside Sculpt.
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

/// The mode dropdown click: Object -> Edit -> Sculpt -> Infinimesh -> Object. Without a mesh only Object Mode is reachable.
pub fn cycle(current: ObjectMode, active_is_mesh: bool) -> ObjectMode {
    match (current, active_is_mesh) {
        (_, false) | (ObjectMode::Infinimesh, _) => ObjectMode::Object,
        (ObjectMode::Object, _) => ObjectMode::Edit,
        (ObjectMode::Edit, _) => ObjectMode::Sculpt,
        (ObjectMode::Sculpt, _) => ObjectMode::Infinimesh,
    }
}

/// The mode the header shows: the modes are exclusive (`mode_set`); Edit wins, then Sculpt, then Infinimesh.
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
    fn infinimesh_toggles_and_swaps_with_other_modes() {
        assert_eq!(toggle_infinimesh(ObjectMode::Object, true), ObjectMode::Infinimesh);
        assert_eq!(toggle_infinimesh(ObjectMode::Sculpt, true), ObjectMode::Infinimesh);
        assert_eq!(toggle_infinimesh(ObjectMode::Infinimesh, false), ObjectMode::Object);
        assert_eq!(toggle_infinimesh(ObjectMode::Object, false), ObjectMode::Object);
        assert_eq!(toggle_edit(ObjectMode::Infinimesh, true), ObjectMode::Edit);
    }

    #[test]
    fn dropdown_cycles_all_four_modes() {
        let mut m = ObjectMode::Object;
        let seen: Vec<_> = (0..4).map(|_| { m = cycle(m, true); m }).collect();
        assert_eq!(seen, [ObjectMode::Edit, ObjectMode::Sculpt, ObjectMode::Infinimesh, ObjectMode::Object]);
        assert_eq!(cycle(ObjectMode::Sculpt, false), ObjectMode::Object);
    }

    #[test]
    fn mode_of_is_exclusive() {
        assert_eq!(mode_of(false, false, true), ObjectMode::Infinimesh);
        assert_eq!(mode_of(false, true, true), ObjectMode::Sculpt);
        assert_eq!(mode_of(true, true, true), ObjectMode::Edit);
        assert_eq!(mode_of(false, false, false), ObjectMode::Object);
    }
}
