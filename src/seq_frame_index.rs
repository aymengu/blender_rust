//! Port of `give_frame_index` (sequencer/intern/strip_time.cc).
//! `strip_retiming_evaluate` is passed in as `retiming` (frame index -> factor) when the strip
//! has retiming keys.
#![allow(dead_code)]

use crate::seq_strip_handles::transform_single_image_check;
use crate::seq_strip_time::{Strip, StripType};

pub const SEQ_REVERSE_FRAMES: u32 = 1 << 7;

pub fn give_frame_index(
    strip: &Strip,
    scene_fps: f32,
    timeline_frame: f32,
    retiming: Option<&dyn Fn(f32) -> f32>,
) -> f32 {
    let sta = strip.content_start();
    let end = if strip.is_effect {
        strip.right_handle(scene_fps) as f32
    } else {
        strip.content_end(scene_fps) - 1.0
    };
    if end < sta {
        return -1.0;
    }
    if strip.kind == StripType::Image && transform_single_image_check(strip) {
        return 0.0;
    }
    let mut frame_index = if strip.flag & SEQ_REVERSE_FRAMES != 0 {
        end - timeline_frame
    } else {
        timeline_frame - sta
    };
    frame_index = frame_index.max(0.0);
    frame_index *= strip.source_playback_rate_factor(scene_fps);
    if let (Some(_), Some(eval)) = (strip.retiming_last_key_frame, retiming) {
        frame_index = eval(frame_index) * strip.source_duration() as f32;
    }
    let frame_index_max = if strip.is_effect { end - sta } else { strip.source_duration() as f32 - 1.0 };
    frame_index = frame_index.clamp(0.0, frame_index_max);
    if strip.strobe > 1.0 {
        frame_index -= (frame_index as f64 % strip.strobe as f64) as f32;
    }
    frame_index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seq_strip_handles::SEQ_SINGLE_FRAME_CONTENT;
    use crate::seq_strip_time::SEQ_AUTO_PLAYBACK_RATE;

    fn strip() -> Strip {
        Strip { start: 10.0, len: 100, ..Default::default() }
    }

    #[test]
    fn plain_and_clamped_before_after_range() {
        let s = strip();
        assert_eq!(give_frame_index(&s, 24.0, 15.0, None), 5.0);
        assert_eq!(give_frame_index(&s, 24.0, 0.0, None), 0.0);
        assert_eq!(give_frame_index(&s, 24.0, 500.0, None), 99.0);
    }

    #[test]
    fn reverse_speed_factor_strobe_and_single_image() {
        let mut s = strip();
        s.flag = SEQ_REVERSE_FRAMES;
        assert_eq!(give_frame_index(&s, 24.0, 15.0, None), 104.0f32.min(99.0));
        let mut r = strip();
        r.flag = SEQ_AUTO_PLAYBACK_RATE;
        r.media_playback_rate = 12.0; // duration 200, factor 0.5
        assert_eq!(give_frame_index(&r, 24.0, 30.0, None), 10.0);
        let mut b = strip();
        b.strobe = 4.0;
        assert_eq!(give_frame_index(&b, 24.0, 21.0, None), 8.0);
        let img = Strip { kind: StripType::Image, flag: SEQ_SINGLE_FRAME_CONTENT, ..strip() };
        assert_eq!(give_frame_index(&img, 24.0, 50.0, None), 0.0);
    }

    #[test]
    fn effect_range_empty_strip_and_retiming() {
        let e = Strip { is_effect: true, has_inputs: true, startdisp: 10, enddisp: 30, start: 10.0, ..Default::default() };
        assert_eq!(give_frame_index(&e, 24.0, 100.0, None), 20.0);
        let bad = Strip { start: 10.0, len: 0, ..Default::default() };
        assert_eq!(give_frame_index(&bad, 24.0, 12.0, None), -1.0);
        let mut t = strip();
        t.retiming_last_key_frame = Some(110);
        let half = |_f: f32| 0.5;
        assert_eq!(give_frame_index(&t, 24.0, 20.0, Some(&half)), 50.0);
    }
}
