//! Port of `seq_time_gap_info_get` and `timeline_boundbox` x-range (strip_time.cc).
//! `strips` is the flat `query_all_strips` list.
#![allow(dead_code)]

use crate::seq_strip_time::Strip;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GapInfo {
    pub gap_start_frame: i32,
    pub gap_length: i32,
    pub gap_exists: bool,
}

/// X range of `timeline_boundbox`: scene range expanded by every strip's handles.
pub fn timeline_bound_x(scene_sfra: i32, scene_efra: i32, strips: &[Strip], fps: f32) -> (f32, f32) {
    let mut xmin = scene_sfra as f32;
    let mut xmax = (scene_efra + 1) as f32;
    for s in strips {
        xmin = xmin.min((s.left_handle() - 1) as f32);
        xmax = xmax.max((s.right_handle(fps) + 1) as f32);
    }
    (xmin, xmax)
}

fn strip_exists_at_frame(strips: &[Strip], fps: f32, frame: i32) -> bool {
    strips.iter().any(|s| s.intersects_frame(fps, frame))
}

pub fn seq_time_gap_info_get(
    scene_sfra: i32,
    scene_efra: i32,
    fps: f32,
    strips: &[Strip],
    initial_frame: i32,
) -> GapInfo {
    let (xmin, xmax) = timeline_bound_x(scene_sfra, scene_efra, strips, fps);
    let (sfra, efra) = (xmin as i32, xmax as i32);
    let mut info = GapInfo::default();
    let mut frame = initial_frame;
    if !strip_exists_at_frame(strips, fps, initial_frame) {
        while frame >= sfra {
            if strip_exists_at_frame(strips, fps, frame) {
                break;
            }
            frame -= 1;
        }
        info.gap_start_frame = frame + 1;
        frame = initial_frame;
    } else {
        while frame <= efra {
            if !strip_exists_at_frame(strips, fps, frame) {
                info.gap_start_frame = frame;
                break;
            }
            frame += 1;
        }
    }
    while frame <= efra {
        if strip_exists_at_frame(strips, fps, frame) {
            info.gap_length = frame - info.gap_start_frame;
            info.gap_exists = true;
            break;
        }
        frame += 1;
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: f32, len: i32) -> Strip {
        Strip { start, len, ..Default::default() }
    }

    #[test]
    fn inside_gap_between_two_strips() {
        let strips = [at(0.0, 10), at(20.0, 10)];
        let g = seq_time_gap_info_get(0, 30, 24.0, &strips, 14);
        assert_eq!(g, GapInfo { gap_start_frame: 10, gap_length: 10, gap_exists: true });
    }

    #[test]
    fn no_strips_has_no_gap() {
        let g = seq_time_gap_info_get(1, 50, 24.0, &[], 10);
        assert!(!g.gap_exists);
        assert_eq!(g.gap_length, 0);
    }

    #[test]
    fn gap_before_first_strip_and_on_strip_forward_search() {
        let strips = [at(10.0, 5), at(30.0, 5)];
        let g = seq_time_gap_info_get(0, 40, 24.0, &strips, 3);
        assert_eq!((g.gap_start_frame, g.gap_length, g.gap_exists), (-1, 11, true));
        let h = seq_time_gap_info_get(0, 40, 24.0, &strips, 12);
        assert_eq!((h.gap_start_frame, h.gap_length, h.gap_exists), (15, 15, true));
    }
}
