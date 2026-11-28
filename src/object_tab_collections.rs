//! Body of `OBJECT_PT_collections` (properties_object.py:186): an `Add to Collection` button with an add icon button,
//! then per collection of `users_collection` a box with the name, the remove X and the `COLLECTION_MT_context_menu`
//! arrow, and a box with `instance_offset`.
//! Deviation: collections are not linked to objects in the scene yet, every object is in the startup "Collection"
//! (the outliner's row); the instance offset is 0, 0, 0; row heights are estimates, not measured.

use crate::area::Rcti;
use crate::modifier_panel::{Style, Widget};
use crate::userdef::UserDef;

/// `obj.users_collection`.
pub fn users_collection() -> Vec<&'static str> {
    vec!["Collection"]
}

const PAD: f32 = 7.5;
const ROW: f32 = 20.0;
const GAP: f32 = 6.0;
const BOX: f32 = 28.0;

fn sc(user: &UserDef, v: f32) -> i32 {
    (v * user.scale_factor as f32).round() as i32
}

pub fn body_height(user: &UserDef, n: usize) -> i32 {
    sc(user, PAD * 2.0 + ROW + n as f32 * (GAP + 2.0 * BOX + 1.0))
}

pub fn widgets(user: &UserDef, colls: &[&str], ix0: i32, ix1: i32, body_top: i32) -> Vec<Widget> {
    let cell = user.widget_unit;
    let mut out = Vec::new();
    let mut w = |xmin, xmax, ymax: i32, h: i32, label: &str, style, centered| {
        out.push(Widget { rect: Rcti { xmin, xmax, ymin: ymax - h + 1, ymax }, label: label.into(), style, action: None, centered });
    };
    let mut y = body_top - sc(user, PAD);
    w(ix0, ix1 - cell, y, cell, "Add to Collection", Style::Button, false);
    w(ix1 - cell + 1, ix1, y, cell, "+", Style::Button, true);
    y -= sc(user, ROW);
    for name in colls {
        y -= sc(user, GAP);
        let (bh, inset) = (sc(user, BOX), (sc(user, BOX) - cell) / 2);
        w(ix0, ix1, y, bh, "", Style::Frame { open: true, active: false }, false);
        let fy = y - inset;
        w(ix0 + inset, ix1 - 2 * cell - inset, fy, cell, name, Style::Field, false);
        w(ix1 - 2 * cell - inset + 1, ix1 - cell - inset, fy, cell, "\u{d7}", Style::Button, true);
        w(ix1 - cell - inset + 1, ix1 - inset, fy, cell, "", Style::MenuIcon, false);
        y -= bh + 1;
        w(ix0, ix1, y, bh, "", Style::Frame { open: true, active: false }, false);
        let third = (ix1 - ix0 - 2 * inset) / 3;
        for i in 0..3 {
            let x = ix0 + inset + i * third;
            w(x, x + third - 1, y - inset, cell, "0 m", Style::PropBox { corners: 0 }, false);
        }
        y -= bh;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_object_is_in_the_startup_collection() {
        assert_eq!(users_collection(), ["Collection"]);
    }

    #[test]
    fn rows_fit_the_body_and_grow_per_collection() {
        let user = UserDef::from_window_scale(1.0);
        let w = widgets(&user, &["Collection"], 40, 300, 700);
        assert_eq!(w.len(), 2 + 4 + 4);
        assert_eq!(w[0].label, "Add to Collection");
        assert!(w.iter().all(|w| w.rect.ymin > 700 - body_height(&user, 1) && w.rect.xmin >= 40 && w.rect.xmax <= 300));
        assert!(body_height(&user, 2) > body_height(&user, 1));
        assert_eq!(widgets(&user, &[], 40, 300, 700).len(), 2);
    }
}
