//! Port of Strip time getters (sequencer/intern/strip_time.cc): content range and handles.
//! Retiming keys (`retiming_has_keys`/`retiming_key_frame_get`) are passed as
//! `retiming_last_key_frame`; the key table itself is not ported here.
#![allow(dead_code)]

pub const SEQ_AUTO_PLAYBACK_RATE: u32 = 1 << 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StripType {
    #[default]
    Other,
    Movie,
    Sound,
    Scene,
    Image,
}

/// Subset of `Strip` DNA read by the time functions.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    pub kind: StripType,
    pub flag: u32,
    pub media_playback_rate: f32,
    pub start: f32,
    pub startofs: i32,
    pub endofs: f32,
    pub len: i32,
    pub startdisp: i32,
    pub enddisp: i32,
    /// `input1 || input2` (effect strips use the display range).
    pub has_inputs: bool,
    pub sound_offset: f32,
    /// `sound->offset_time` when a sound is attached.
    pub sound_offset_time: Option<f32>,
    /// Linked scene frame range `(sfra, efra)` for scene strips.
    pub scene_range: Option<(i32, i32)>,
    pub anim_startofs: i32,
    pub anim_endofs: i32,
    /// Frame of the last retiming key, when the strip has retiming keys.
    pub retiming_last_key_frame: Option<i32>,
    /// `Strip::is_effect()`.
    pub is_effect: bool,
    pub strobe: f32,
}

fn round_fl_to_int(f: f32) -> i32 {
    f.round() as i32
}

impl Strip {
    pub fn source_playback_rate_factor(&self, scene_fps: f32) -> f32 {
        if self.flag & SEQ_AUTO_PLAYBACK_RATE == 0 || self.media_playback_rate == 0.0 {
            return 1.0;
        }
        self.media_playback_rate / scene_fps
    }

    pub fn content_start(&self) -> f32 {
        self.start
    }

    pub fn source_duration(&self) -> i32 {
        if let (Some((sfra, efra)), StripType::Scene) = (self.scene_range, self.kind) {
            let new_length = (efra - sfra + 1 - self.anim_startofs - self.anim_endofs) as f32;
            return new_length.max(0.0) as i32;
        }
        self.len
    }

    pub fn end_offset(&self) -> f32 {
        if self.kind == StripType::Scene {
            return self.source_duration() as f32 - (self.len as f32 - self.endofs);
        }
        self.endofs
    }

    pub fn rounded_sound_offset(&self, scene_fps: f32) -> i32 {
        match (self.kind, self.sound_offset_time) {
            (StripType::Sound, Some(t)) => round_fl_to_int((t + self.sound_offset) * scene_fps),
            _ => 0,
        }
    }

    pub fn content_duration(&self, scene_fps: f32) -> i32 {
        if let Some(last_key_frame) = self.retiming_last_key_frame {
            let sound_offset = self.rounded_sound_offset(scene_fps);
            return last_key_frame - self.content_start() as i32 - sound_offset;
        }
        (self.source_duration() as f32 / self.source_playback_rate_factor(scene_fps)) as i32
    }

    pub fn content_end(&self, scene_fps: f32) -> f32 {
        self.content_start() + self.content_duration(scene_fps) as f32
    }

    pub fn left_handle(&self) -> i32 {
        if self.has_inputs {
            return self.startdisp;
        }
        (self.start + self.startofs as f32) as i32
    }

    pub fn right_handle(&self, scene_fps: f32) -> i32 {
        if self.has_inputs {
            return self.enddisp;
        }
        (self.content_end(scene_fps) - self.end_offset()) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip() -> Strip {
        Strip { start: 10.0, len: 100, startofs: 5, endofs: 20.0, ..Default::default() }
    }

    #[test]
    fn handles_with_offsets() {
        let s = strip();
        assert_eq!(s.left_handle(), 15);
        assert_eq!(s.right_handle(24.0), 90);
        let e = Strip { has_inputs: true, startdisp: 3, enddisp: 8, ..strip() };
        assert_eq!((e.left_handle(), e.right_handle(24.0)), (3, 8));
    }

    #[test]
    fn content_range_and_playback_rate() {
        let mut s = strip();
        assert_eq!((s.content_duration(24.0), s.content_end(24.0)), (100, 110.0));
        s.flag = SEQ_AUTO_PLAYBACK_RATE;
        s.media_playback_rate = 12.0;
        assert_eq!(s.content_duration(24.0), 200);
        s.media_playback_rate = 0.0;
        assert_eq!(s.content_duration(24.0), 100);
    }

    #[test]
    fn retiming_sound_offset_and_scene_duration() {
        let mut s = strip();
        s.retiming_last_key_frame = Some(60);
        s.kind = StripType::Sound;
        s.sound_offset_time = Some(0.5);
        s.sound_offset = 0.0;
        assert_eq!(s.content_duration(24.0), 60 - 10 - 12);
        let sc = Strip { kind: StripType::Scene, scene_range: Some((1, 50)), anim_startofs: 2, anim_endofs: 3, len: 60, endofs: 4.0, ..Default::default() };
        assert_eq!(sc.source_duration(), 45);
        assert_eq!(sc.end_offset(), 45.0 - 56.0);
    }
}
