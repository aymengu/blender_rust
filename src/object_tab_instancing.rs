//! Body of `OBJECT_PT_instancing` (properties_object.py:285): the `instance_type` row drawn with `expand=True`, items
//! from `rna_Object_instance_type_itemf` (rna_object.cc:822): None | Collection for an empty, None | Vertices | Faces
//! otherwise (`instance_items_nogroup`, rna_object.cc:179). `instance_type` is NONE (`ob->transflag` has no `OB_DUPLI`
//! bit by default) and there are no particle systems, so nothing is drawn below the row.
//! Deviations: the instance type is not stored per object (the row cannot be changed yet), the panel is not hidden for
//! cameras and lights (`poll`: MESH, EMPTY, FONT), the Scale by Face Size sub-panel is not drawn.

use crate::object_tab_relations::{Kind, Row};
use crate::scene::{Object, ObjectData};

/// The labels of `instance_type` for `o`.
pub fn items(o: &Object) -> &'static [&'static str] {
    match o.data {
        ObjectData::Empty(_) => &["None", "Collection"],
        _ => &["None", "Vertices", "Faces"],
    }
}

pub fn groups(o: &Object) -> Vec<Vec<Row>> {
    vec![vec![Row { label: "", value: items(o).join("\t"), kind: Kind::Expand, active: true, caption: "None" }]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Rcti;
    use crate::modifier_panel::Style;
    use crate::scene::Scene;
    use crate::userdef::UserDef;

    #[test]
    fn mesh_and_empty_items_follow_instance_type_itemf() {
        let s = Scene::startup();
        let cube = s.objects.iter().find(|o| o.name == "Cube").unwrap();
        assert_eq!(items(cube), ["None", "Vertices", "Faces"]);
        let mut e = cube.clone();
        e.data = ObjectData::Empty(crate::scene::EmptyKind::PlainAxes);
        assert_eq!(items(&e), ["None", "Collection"]);
        let g = groups(cube);
        assert_eq!((g.len(), g[0].len(), g[0][0].caption), (1, 1, "None"));
    }

    #[test]
    fn expanded_row_splits_the_width_and_presses_none() {
        let user = UserDef::from_window_scale(1.0);
        let s = Scene::startup();
        let g = groups(&s.objects.iter().find(|o| o.name == "Cube").unwrap());
        let w = crate::object_tab_relations::widgets(&user, &g, 40, 339, 700);
        assert_eq!(w.iter().map(|w| w.label.as_str()).collect::<Vec<_>>(), ["None", "Vertices", "Faces"]);
        assert_eq!(w.iter().map(|w| w.style).collect::<Vec<_>>(), [Style::Selected, Style::Button, Style::Button]);
        let r: Vec<Rcti> = w.iter().map(|w| w.rect).collect();
        assert_eq!((r[0].xmin, r[2].xmax), (40, 339));
        assert!(r.windows(2).all(|p| p[1].xmin == p[0].xmax + 1 && p[0].ymax == p[1].ymax));
    }
}
