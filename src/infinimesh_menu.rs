//! The Infinimesh pull-down of the 3D viewport header (Infinimesh Mode): the quad budget of the display mesh.
//! Rows follow the `sculpt_menu::Row` layout of the other header pull-downs (`VIEW3D_MT_*` in `space_view3d.py`).

use crate::sculpt_menu::Row;

const fn quads(label: &'static str, props: &'static [(&'static str, &'static str)]) -> Row {
    Row::Operator { idname: "infinimesh.set_quads", label, props, checkbox: None }
}

pub const ROWS: &[Row] = &[
    quads("1K Quads", &[("quads", "1024")]),
    quads("4K Quads", &[("quads", "4096")]),
    quads("16K Quads", &[("quads", "16384")]),
    quads("64K Quads", &[("quads", "65536")]),
];

/// The quad budget a row of this menu sets.
pub fn quads_of_row(row: &Row) -> Option<usize> {
    match row {
        Row::Operator { idname: "infinimesh.set_quads", props, .. } => props.iter().find(|(k, _)| *k == "quads").and_then(|(_, v)| v.parse().ok()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_map_to_budgets() {
        let b: Vec<_> = ROWS.iter().map(|r| quads_of_row(r)).collect();
        assert_eq!(b, [Some(1024), Some(4096), Some(16384), Some(65536)]);
        assert_eq!(quads_of_row(&Row::Separator), None);
    }
}
