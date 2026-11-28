//! Open state of the subpanels of a modifier panel (`ModifierData::ui_expand_flag`, bit 0 the root panel, bit `k + 1`
//! the `k`-th subpanel in registration order, `UI_SUBPANEL_DATA_EXPAND_1..`). Subpanels are registered closed
//! (`PANEL_TYPE_DEFAULT_CLOSED`, MOD_ui_common.cc:516; Multires opens Subdivision, MOD_multires.cc:58) except where the kind's `init_data` sets a bit: Array opens
//! Relative Offset (`UI_SUBPANEL_DATA_EXPAND_1`, MOD_array.cc:61). `ModFlags::subpanels_toggled` keeps the bits
//! clicked away from that default; a header click (`ui_handle_panel_header`) flips one.

use crate::modifiers::{ModFlags, Modifier};
use crate::scene::Scene;

/// Subpanels open when the modifier is added, as bits `1 << k`.
pub fn default_open(m: &Modifier) -> u16 {
    match m {
        Modifier::Array { .. } | Modifier::Multires(_) => 1,
        _ => 0,
    }
}

/// Is subpanel `k` open?
pub fn is_open(m: &Modifier, toggled: u16, k: usize) -> bool {
    (default_open(m) ^ toggled) & (1 << k) != 0
}

impl Scene {
    /// A click on the header of subpanel `k` of modifier `i` of the active object. UI state: no undo step.
    pub fn panel_toggle_subpanel(&mut self, i: usize, k: usize) -> bool {
        let Some(idx) = self.active.and_then(|id| self.index_of(id)) else { return false };
        let o = &mut self.objects[idx];
        if i >= o.modifiers.len() || k >= 16 {
            return false;
        }
        o.mod_flags.resize(o.modifiers.len(), ModFlags::default());
        o.mod_flags[i].subpanels_toggled ^= 1 << k;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_opens_relative_offset_and_clicks_flip() {
        let a = Modifier::array(2);
        assert!(is_open(&a, 0, 0) && !is_open(&a, 0, 1));
        assert!(!is_open(&a, 1, 0) && is_open(&a, 2, 1));
        assert!(!is_open(&Modifier::Triangulate, 0, 0));
    }

    #[test]
    fn toggling_stores_the_bit_on_the_modifier() {
        let mut s = Scene::startup();
        assert!(!s.panel_toggle_subpanel(0, 0), "no modifier yet");
        let id = s.active.unwrap();
        let i = s.index_of(id).unwrap();
        s.objects[i].modifiers.push(Modifier::array(2));
        assert!(s.panel_toggle_subpanel(0, 2));
        assert_eq!(s.objects[i].mod_flags[0].subpanels_toggled, 4);
        assert!(s.panel_toggle_subpanel(0, 2));
        assert_eq!(s.objects[i].mod_flags[0].subpanels_toggled, 0);
    }
}
