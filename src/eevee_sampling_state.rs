//! Port of `Sampling::end_sync` accumulation state (eevee_sampling.cc/.hh).
#![allow(dead_code)]

pub const INTERACTIVE_SAMPLE_AA: u64 = 8;
pub const INTERACTIVE_SAMPLE_RAYTRACE: u64 = 32;
pub const INTERACTIVE_SAMPLE_VOLUME: u64 = 32;
pub const INTERACTIVE_SAMPLE_MAX: u64 =
    INTERACTIVE_SAMPLE_AA * INTERACTIVE_SAMPLE_RAYTRACE * INTERACTIVE_SAMPLE_VOLUME;
pub const INTERACTIVE_MODE_THRESHOLD: i64 = 3;

#[derive(Clone, Debug, Default)]
pub struct SamplingState {
    pub sample: u64,
    pub viewport_sample: i64,
    pub reset: bool,
    pub interactive_mode: bool,
}

impl SamplingState {
    /// `Sampling::reset`: tag accumulation for reset on the next end_sync.
    pub fn reset(&mut self) {
        self.reset = true;
    }

    pub fn is_reset(&self) -> bool {
        self.reset
    }

    /// `Sampling::end_sync`. `taa_reprojection` is `SCE_EEVEE_TAA_REPROJECTION`.
    pub fn end_sync(&mut self, is_viewport: bool, taa_reprojection: bool, is_viewport_image_render: bool) {
        if self.reset {
            self.viewport_sample = 0;
        }
        if !is_viewport {
            return;
        }
        self.interactive_mode = self.viewport_sample < INTERACTIVE_MODE_THRESHOLD;
        let disabled = !taa_reprojection || is_viewport_image_render;
        if disabled {
            self.interactive_mode = false;
            self.sample = self.viewport_sample as u64;
        } else if self.interactive_mode {
            if (self.viewport_sample as u64) < INTERACTIVE_SAMPLE_MAX {
                self.sample %= INTERACTIVE_SAMPLE_MAX;
            } else {
                self.sample = INTERACTIVE_SAMPLE_MAX;
            }
        }
    }

    /// End of `Sampling::step`: advance counters and clear the reset tag.
    pub fn step_end(&mut self) {
        self.viewport_sample += 1;
        self.sample += 1;
        self.reset = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_zeroes_viewport_sample_and_step_clears_tag() {
        let mut s = SamplingState { viewport_sample: 7, sample: 7, ..Default::default() };
        s.reset();
        assert!(s.is_reset());
        s.end_sync(true, true, false);
        assert_eq!(s.viewport_sample, 0);
        s.step_end();
        assert!(!s.is_reset());
        assert_eq!((s.viewport_sample, s.sample), (1, 8));
    }

    #[test]
    fn interactive_until_threshold_then_static() {
        let mut s = SamplingState::default();
        for i in 0..3 {
            s.end_sync(true, true, false);
            assert!(s.interactive_mode, "sample {i}");
            s.step_end();
        }
        s.end_sync(true, true, false);
        assert!(!s.interactive_mode);
        assert_eq!(s.sample, 3);
    }

    #[test]
    fn disabled_reprojection_forces_static_sample_equals_viewport_sample() {
        let mut s = SamplingState { sample: 99, viewport_sample: 1, ..Default::default() };
        s.end_sync(true, false, false);
        assert!(!s.interactive_mode);
        assert_eq!(s.sample, 1);
        let mut t = SamplingState { sample: 50, viewport_sample: 2, ..Default::default() };
        t.end_sync(true, true, true);
        assert!(!t.interactive_mode);
        assert_eq!(t.sample, 2);
    }

    #[test]
    fn non_viewport_leaves_state_and_interactive_sample_loops() {
        let mut s = SamplingState { sample: 5, viewport_sample: 1, ..Default::default() };
        s.end_sync(false, true, false);
        assert!(!s.interactive_mode);
        assert_eq!(s.sample, 5);
        let mut l = SamplingState { sample: INTERACTIVE_SAMPLE_MAX + 4, viewport_sample: 1, ..Default::default() };
        l.end_sync(true, true, false);
        assert_eq!(l.sample, 4);
    }
}
