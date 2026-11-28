//! Checkboxes of ported modifier panel bodies that edit a setting the Rust modifier stores: Mirror `use_mirror_merge`
//! (`MOD_MIR_NO_MERGE` cleared, MOD_mirror.cc:170) and Solidify `use_even_offset` (MOD_solidify.cc:96). A click
//! flips the flag in one undo step and makes the modifier active, like the axis toggles.

use crate::modifiers::Modifier;
use crate::scene::Scene;

/// Which stored flag a checkbox edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    MirrorMerge,
    SolidifyEven,
}

impl Scene {
    /// Flips `flag` of modifier `i` of the active object; false when the modifier has no such flag.
    pub fn panel_toggle_flag(&mut self, i: usize, flag: Flag) -> bool {
        self.edit_active_object(|o| {
            let on = match (o.modifiers.get_mut(i), flag) {
                (Some(Modifier::Mirror { merge, .. }), Flag::MirrorMerge) => merge,
                (Some(Modifier::Solidify { even, .. }), Flag::SolidifyEven) => even,
                _ => return false,
            };
            *on = !*on;
            o.active_modifier = i;
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_flip_on_their_kind_only_and_undo() {
        let mut s = Scene::startup();
        let idx = s.index_of(s.active.unwrap()).unwrap();
        s.objects[idx].modifiers = vec![Modifier::mirror(0), Modifier::solidify()];
        assert!(s.panel_toggle_flag(0, Flag::MirrorMerge));
        assert!(matches!(s.objects[idx].modifiers[0], Modifier::Mirror { merge: false, .. }));
        assert!(s.panel_toggle_flag(1, Flag::SolidifyEven));
        assert!(matches!(s.objects[idx].modifiers[1], Modifier::Solidify { even: true, .. }));
        assert_eq!(s.objects[idx].active_modifier, 1);
        assert!(!s.panel_toggle_flag(0, Flag::SolidifyEven) && !s.panel_toggle_flag(5, Flag::MirrorMerge));
        assert!(s.undo());
        assert!(matches!(s.objects[s.index_of(s.active.unwrap()).unwrap()].modifiers[1], Modifier::Solidify { even: false, .. }));
    }
}
