//! Port of Strip handle setters (sequencer/intern/strip_time.cc).
//! The follow-up `strip_time_update_effects_strip_range` / `time_update_meta_strip_range`
//! calls need the strip graph and are left to the caller.
#![allow(dead_code)]

use crate::seq_strip_time::{Strip, StripType};

pub const SEQ_SINGLE_FRAME_CONTENT: u32 = 1 << 18;

/// `transform_single_image_check` (strip_transform.cc).
pub fn transform_single_image_check(strip: &Strip) -> bool {
    strip.flag & SEQ_SINGLE_FRAME_CONTENT != 0
}

impl Strip {
    pub fn content_start_set(&mut self, timeline_frame: i32) {
        self.start = timeline_frame as f32;
    }

    pub fn source_duration_set(&mut self, new_source_duration: i32) {
        self.len = new_source_duration;
    }

    pub fn end_offset_set(&mut self, new_end_offset: f32) {
        if self.kind == StripType::Scene {
            self.len = self.source_duration();
        }
        self.endofs = new_end_offset;
    }

    pub fn left_handle_set(&mut self, scene_fps: f32, mut timeline_frame: i32) {
        let right_orig = self.right_handle(scene_fps);
        if timeline_frame >= right_orig {
            timeline_frame = right_orig - 1;
        }
        let offset = timeline_frame as f32 - self.content_start();
        if transform_single_image_check(self) {
            self.content_start_set(timeline_frame);
            let end = self.end_offset() + offset;
            self.end_offset_set(end);
        } else {
            self.startofs = offset as i32;
        }
        self.startdisp = timeline_frame;
    }

    pub fn right_handle_set(&mut self, scene_fps: f32, mut timeline_frame: i32) {
        let left_orig = self.left_handle();
        if timeline_frame <= left_orig {
            timeline_frame = left_orig + 1;
        }
        let end = self.content_end(scene_fps) - timeline_frame as f32;
        self.end_offset_set(end);
        self.enddisp = timeline_frame;
    }

    pub fn handles_set(&mut self, scene_fps: f32, left_frame: i32, right_frame: i32) {
        debug_assert!(left_frame < right_frame);
        if left_frame >= self.right_handle(scene_fps) {
            self.right_handle_set(scene_fps, right_frame);
            self.left_handle_set(scene_fps, left_frame);
        } else {
            self.left_handle_set(scene_fps, left_frame);
            self.right_handle_set(scene_fps, right_frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip() -> Strip {
        Strip { start: 10.0, len: 100, ..Default::default() }
    }

    #[test]
    fn left_handle_clamps_before_right_handle_and_sets_offset() {
        let mut s = strip();
        s.left_handle_set(24.0, 30);
        assert_eq!((s.left_handle(), s.startofs, s.startdisp), (30, 20, 30));
        s.left_handle_set(24.0, 500);
        assert_eq!(s.left_handle(), 109);
    }

    #[test]
    fn right_handle_clamps_after_left_and_sets_end_offset() {
        let mut s = strip();
        s.right_handle_set(24.0, 90);
        assert_eq!((s.right_handle(24.0), s.endofs, s.enddisp), (90, 20.0, 90));
        s.right_handle_set(24.0, -5);
        assert_eq!(s.right_handle(24.0), 11);
    }

    #[test]
    fn single_image_moves_start_and_handles_set_order() {
        let mut s = Strip { flag: SEQ_SINGLE_FRAME_CONTENT, ..strip() };
        s.left_handle_set(24.0, 20);
        assert_eq!((s.start, s.startofs, s.endofs), (20.0, 0, -10.0));
        let mut t = strip();
        t.right_handle_set(24.0, 40);
        t.handles_set(24.0, 60, 80);
        assert_eq!((t.left_handle(), t.right_handle(24.0)), (60, 80));
    }
}
