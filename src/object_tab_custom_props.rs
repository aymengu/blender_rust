//! Body of `OBJECT_PT_custom_props` = `rna_prop_ui.draw` (rna_prop_ui.py:165): the `wm.properties_add` "New" button,
//! a separator, then one split row per custom property sorted by key (`items.sort()`): the key right aligned in the
//! label column and the value field. `unique_name` is the name picker of `WM_OT_properties_add` (wm.py:2163):
//! "prop", then "prop1", "prop2"... The new property is a float with default 1.0 (`rna_idprop_ui_create`).
//! Deviations: only float properties; the edit (gear) and remove (X) icons after the field are not drawn; properties
//! are not stored on the object yet, so the panel shows the New button only.

use crate::object_tab_relations::{Kind, Row};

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
