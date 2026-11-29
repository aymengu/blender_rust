//! Layout and hit testing of the Options section of the Shading popover
//! (`VIEW3D_PT_shading_options.draw`, `scripts/startup/bl_ui/space_view3d.py`).
//! Solid shading lists "Backface Culling" then "X-Ray"; wireframe shading lists only "X-Ray"
//! (`show_xray_wireframe`). Outline, specular, shadow and depth of field rows are not modelled yet.
//! Pure geometry and flags: no GPU, no drawing.

use crate::area::{fill_rect, Rcti};
use crate::font;
use crate::theme::Rgba;
use crate::userdef::UserDef;

const OUTLINE: Rgba = Rgba::hex(0x242424ff);
const INNER: Rgba = Rgba::hex(0x181818ff);
const TEXT: Rgba = Rgba::hex(0xddddddff);
const BOX: Rgba = Rgba::hex(0x545454ff);
const BOX_ON: Rgba = Rgba::hex(0x4772b3ff);

/// The shading flags the Options section edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShadingOptions {
    /// `V3D_SHADING_BACKFACE_CULLING` (`show_backface_culling`, solid only).
    pub backface_culling: bool,
    /// `V3D_SHADING_XRAY` (`show_xray`, solid).
    pub xray: bool,
    /// `V3D_SHADING_XRAY_WIREFRAME` (`show_xray_wireframe`, wireframe).
    pub xray_wireframe: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub id: &'static str,
    pub text: &'static str,
    pub checked: bool,
    pub rect: Rcti,
}

pub struct Layout {
    pub panel: Rcti,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Outside,
    Inside,
    /// A checkbox flipped; carries the new state.
    Toggled(&'static str, bool),
}

/// Row ids and labels in Blender order for the given shading type.
fn rows(wire: bool, o: &ShadingOptions) -> Vec<(&'static str, &'static str, bool)> {
    if wire {
        vec![("show_xray_wireframe", "X-Ray", o.xray_wireframe)]
    } else {
        vec![("show_backface_culling", "Backface Culling", o.backface_culling), ("show_xray", "X-Ray", o.xray)]
    }
}

/// The section opened at window position `pos` (top left, y up) in a `win_w` x `win_h` window.
pub fn layout(user: &UserDef, wire: bool, o: &ShadingOptions, pos: [i32; 2], win_w: i32, win_h: i32) -> Layout {
    let unit = user.widget_unit;
    let margin = (unit / 5).max(2);
    let list = rows(wire, o);
    let width = 12 * unit + 2 * margin;
    let height = 2 * margin + unit * list.len() as i32;
    let mut xmin = pos[0];
    let mut ymax = pos[1];
    if xmin + width - 1 > win_w - 1 {
        xmin = win_w - width;
    }
    if ymax - height + 1 < 0 {
        ymax = height - 1;
    }
    if ymax > win_h - 1 {
        ymax = win_h - 1;
    }
    xmin = xmin.max(0);
    let panel = Rcti { xmin, xmax: xmin + width - 1, ymin: ymax - height + 1, ymax };
    let mut y = panel.ymax - margin;
    let items = list
        .into_iter()
        .map(|(id, text, checked)| {
            let rect = Rcti { xmin: panel.xmin + margin, xmax: panel.xmax - margin, ymax: y, ymin: y - unit + 1 };
            y -= unit;
            Item { id, text, checked, rect }
        })
        .collect();
    Layout { panel, items }
}

pub fn item_at(l: &Layout, xy: [i32; 2]) -> Option<&Item> {
    l.items.iter().find(|i| i.rect.isect_pt_v(xy))
}

fn flag_mut<'a>(o: &'a mut ShadingOptions, id: &str) -> Option<&'a mut bool> {
    Some(match id {
        "show_backface_culling" => &mut o.backface_culling,
        "show_xray" => &mut o.xray,
        "show_xray_wireframe" => &mut o.xray_wireframe,
        _ => return None,
    })
}

/// A press at `xy`: flips the checkbox under it, reports a click outside the panel.
pub fn press(l: &Layout, xy: [i32; 2], o: &mut ShadingOptions) -> Press {
    if !l.panel.isect_pt_v(xy) {
        return Press::Outside;
    }
    match item_at(l, xy) {
        Some(item) => match flag_mut(o, item.id) {
            Some(f) => {
                *f = !*f;
                Press::Toggled(item.id, *f)
            }
            None => Press::Inside,
        },
        None => Press::Inside,
    }
}

/// Draws the panel: Blender checkbox rows (box, tick when on, label).
pub fn draw(buf: &mut [u32], width: usize, height: usize, user: &UserDef, l: &Layout) {
    let b = user.pixelsize.max(1);
    fill_rect(buf, width, height, l.panel, OUTLINE.to_xrgb());
    let inner = Rcti { xmin: l.panel.xmin + b, xmax: l.panel.xmax - b, ymin: l.panel.ymin + b, ymax: l.panel.ymax - b };
    fill_rect(buf, width, height, inner, INNER.to_xrgb());
    for item in &l.items {
        let side = item.rect.size_y() * 3 / 5;
        let y0 = item.rect.ymin + (item.rect.size_y() - side) / 2;
        let bx = Rcti { xmin: item.rect.xmin + b, xmax: item.rect.xmin + b + side - 1, ymin: y0, ymax: y0 + side - 1 };
        fill_rect(buf, width, height, bx, if item.checked { BOX_ON } else { BOX }.to_xrgb());
        if item.checked {
            let m = (side / 4).max(1);
            fill_rect(buf, width, height, Rcti { xmin: bx.xmin + m, xmax: bx.xmax - m, ymin: bx.ymin + m, ymax: bx.ymax - m }, TEXT.to_xrgb());
        }
        let label = Rcti { xmin: bx.xmax + 1 + side / 2, ..item.rect };
        font::draw_label(buf, width, height, user, label, item.text, TEXT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> UserDef {
        UserDef::from_window_scale(1.0)
    }

    fn open(wire: bool, o: &ShadingOptions) -> Layout {
        layout(&user(), wire, o, [100, 700], 1200, 800)
    }

    fn center(r: Rcti) -> [i32; 2] {
        [(r.xmin + r.xmax) / 2, (r.ymin + r.ymax) / 2]
    }

    #[test]
    fn solid_rows_follow_blender_order() {
        let l = open(false, &ShadingOptions::default());
        let ids: Vec<_> = l.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, ["show_backface_culling", "show_xray"]);
        assert_eq!(l.items[0].text, "Backface Culling");
        assert!(l.items[0].rect.ymax > l.items[1].rect.ymax);
    }

    #[test]
    fn wireframe_has_only_xray() {
        let l = open(true, &ShadingOptions::default());
        let ids: Vec<_> = l.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, ["show_xray_wireframe"]);
    }

    #[test]
    fn item_at_finds_the_row_under_the_cursor() {
        let l = open(false, &ShadingOptions::default());
        assert_eq!(item_at(&l, center(l.items[1].rect)).map(|i| i.id), Some("show_xray"));
        assert!(item_at(&l, [l.panel.xmin - 5, l.panel.ymax]).is_none());
    }

    #[test]
    fn press_toggles_and_returns_the_new_state() {
        let mut o = ShadingOptions::default();
        let l = open(false, &o);
        let p = center(l.items[0].rect);
        assert_eq!(press(&l, p, &mut o), Press::Toggled("show_backface_culling", true));
        assert!(o.backface_culling && !o.xray);
        assert_eq!(press(&l, p, &mut o), Press::Toggled("show_backface_culling", false));
        assert!(!o.backface_culling);
    }

    #[test]
    fn wireframe_press_flips_only_the_wireframe_flag() {
        let mut o = ShadingOptions::default();
        let l = open(true, &o);
        assert_eq!(press(&l, center(l.items[0].rect), &mut o), Press::Toggled("show_xray_wireframe", true));
        assert!(o.xray_wireframe && !o.xray);
    }

    #[test]
    fn click_outside_and_on_margin() {
        let mut o = ShadingOptions::default();
        let l = open(false, &o);
        assert_eq!(press(&l, [l.panel.xmax + 20, l.panel.ymax], &mut o), Press::Outside);
        assert_eq!(press(&l, [l.panel.xmin, l.panel.ymax], &mut o), Press::Inside);
        assert_eq!(o, ShadingOptions::default());
    }

    #[test]
    fn backface_row_press_reaches_cull_back_enabled() {
        let mut o = ShadingOptions::default();
        assert!(!crate::overlay_facing::cull_back_enabled(false, o.backface_culling));
        let l = open(false, &o);
        press(&l, center(l.items[0].rect), &mut o);
        assert!(crate::overlay_facing::cull_back_enabled(false, o.backface_culling));
    }

    #[test]
    fn panel_stays_inside_the_window() {
        let l = layout(&user(), false, &ShadingOptions::default(), [1190, 5], 1200, 800);
        assert!(l.panel.xmax <= 1199 && l.panel.xmin >= 0 && l.panel.ymin >= 0);
    }
}
