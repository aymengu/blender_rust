//! Body of `OBJECT_PT_custom_props` = `rna_prop_ui.draw` (rna_prop_ui.py:165): the `wm.properties_add` "New" button,
//! a separator, then one split row per custom property sorted by key (`items.sort()`): the key right aligned in the
//! label column and the value field. `unique_name` is the name picker of `WM_OT_properties_add` (wm.py:2163):
//! "prop", then "prop1", "prop2"... The new property is a float with default 1.0 (`rna_idprop_ui_create`).
//! `Scene::add_custom_prop` is `WM_OT_properties_add` on the active object (one undo step).
//! Deviations: only float properties; the edit (gear) and remove (X) icons after the field are not drawn.

use crate::modifier_panel::{Style, Widget};
use crate::object_tab_relations::{Kind, Row};
use crate::scene::Scene;

impl Scene {
    /// `WM_OT_properties_add` on the active object: a float "prop"/"propN" with value 1.0. Returns the new key.
    pub fn add_custom_prop(&mut self) -> Option<String> {
        let i = self.active.and_then(|id| self.index_of(id))?;
        self.push_undo();
        let o = &mut self.objects[i];
        let name = unique_name(o.id_props.iter().map(|p| p.0.as_str()));
        o.id_props.push((name.clone(), 1.0));
        Some(name)
    }
}

/// Whether `p` is on the "New" button of an open Custom Properties panel among `widgets`.
pub fn new_button_at(widgets: &[Widget], p: [i32; 2]) -> bool {
    widgets.iter().any(|w| w.style == Style::Button && w.label == "New" && w.rect.isect_pt_v(p))
}

/// The first of "prop", "prop1", "prop2"... not in `names`.
pub fn unique_name<'a>(names: impl IntoIterator<Item = &'a str> + Clone) -> String {
    let taken = |n: &str| names.clone().into_iter().any(|m| m == n);
    let mut name = "prop".to_string();
    let mut i = 1;
    while taken(&name) {
        name = format!("prop{i}");
        i += 1;
    }
    name
}

/// Rows for the custom properties `props` (key, value) of the context object.
pub fn groups(props: &[(String, f64)]) -> Vec<Vec<Row>> {
    let mut g = vec![vec![Row { label: "New", value: String::new(), kind: Kind::Button, active: true, caption: "" }]];
    let mut sorted: Vec<&(String, f64)> = props.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    if !sorted.is_empty() {
        g.push(sorted.iter().map(|(k, v)| Row { label: "", value: format!("{k}\t{v:.3}"), kind: Kind::Custom, active: true, caption: "" }).collect());
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_name_counts_up_from_prop() {
        assert_eq!(unique_name([]), "prop");
        assert_eq!(unique_name(["prop"]), "prop1");
        assert_eq!(unique_name(["prop", "prop1", "x"]), "prop2");
        assert_eq!(unique_name(["prop1"]), "prop");
    }

    #[test]
    fn add_custom_prop_names_uniquely_and_undoes() {
        let mut s = Scene::startup();
        assert_eq!(s.add_custom_prop().as_deref(), Some("prop"));
        assert_eq!(s.add_custom_prop().as_deref(), Some("prop1"));
        assert_eq!(s.active_object().unwrap().id_props, [("prop".to_string(), 1.0), ("prop1".to_string(), 1.0)]);
        s.undo();
        assert_eq!(s.active_object().unwrap().id_props.len(), 1);
    }

    #[test]
    fn new_button_hit_test() {
        let user = crate::userdef::UserDef::from_window_scale(1.0);
        let w = crate::object_tab_relations::widgets(&user, &groups(&[]), 40, 340, 700);
        let r = w[0].rect;
        assert!(new_button_at(&w, [(r.xmin + r.xmax) / 2, (r.ymin + r.ymax) / 2]));
        assert!(!new_button_at(&w, [r.xmin - 5, r.ymin]));
    }

    #[test]
    fn new_button_then_sorted_values() {
        assert_eq!(groups(&[]).len(), 1);
        let p = vec![("zeta".to_string(), 2.0), ("prop".to_string(), 1.0)];
        let g = groups(&p);
        assert_eq!((g[0][0].label, g[0][0].kind), ("New", Kind::Button));
        assert_eq!(g[1].iter().map(|r| r.value.as_str()).collect::<Vec<_>>(), ["prop\t1.000", "zeta\t2.000"]);
        let user = crate::userdef::UserDef::from_window_scale(1.0);
        let w = crate::object_tab_relations::widgets(&user, &g, 40, 340, 700);
        assert_eq!(w.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(), ["New", "prop", "1.000", "zeta", "2.000"]);
    }
}
