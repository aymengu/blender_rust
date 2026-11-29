//! Port of `Strip::intersects_frame` (strip_time.cc). `source_duration`, `end_offset` and their
//! setters live in `seq_strip_time` / `seq_strip_handles`.
#![allow(dead_code)]

use crate::seq_strip_time::Strip;

impl Strip {
    pub fn intersects_frame(&self, scene_fps: f32, timeline_frame: i32) -> bool {
        self.left_handle() <= timeline_frame && self.right_handle(scene_fps) > timeline_frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seq_strip_time::StripType;

    fn strip() -> Strip {
        Strip { start: 10.0, len: 100, startofs: 5, endofs: 20.0, ..Default::default() }
    }

    #[test]
    fn frame_inside_and_outside_half_open_range() {
        let s = strip(); // handles 15..90
        assert!(!s.intersects_frame(24.0, 14));
        assert!(s.intersects_frame(24.0, 15));
        assert!(s.intersects_frame(24.0, 89));
        assert!(!s.intersects_frame(24.0, 90));
    }

    #[test]
    fn source_duration_set_round_trip_and_scene_end_offset_set() {
        let mut s = strip();
        s.source_duration_set(42);
        assert_eq!(s.source_duration(), 42);
        let mut sc = Strip { kind: StripType::Scene, scene_range: Some((1, 50)), anim_startofs: 2, anim_endofs: 3, len: 60, ..Default::default() };
        sc.end_offset_set(7.0);
        assert_eq!((sc.len, sc.endofs), (45, 7.0));
    }
}
