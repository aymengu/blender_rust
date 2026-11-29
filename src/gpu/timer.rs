//! GPU stage timing and frame rate, ported from infinimesh's `gpu_timer.rs` and `ticks_to_ms`. This is the pure part
//! (ring slots and their state machine, tick conversion, the averaging window); the wgpu `QuerySet` binds to it
//! once the GPU context exists. Nothing here ever waits: a slot that is still in flight is skipped for timing.

/// Readback slots: one being written, the others in flight or being read.
pub const RING: usize = 3;
/// Timestamp slots per frame: cull begin/end, draw begin/end.
pub const QUERIES: u32 = 4;

/// (write slot, read slot) for `frame` in a ring of `ring` slots (clamped to >= 2): the write slot cycles, the read
/// slot is the oldest one, so the two are never equal.
pub fn ring_slot(frame: u64, ring: usize) -> (usize, usize) {
    let r = ring.max(2) as u64;
    let w = (frame % r) as usize;
    (w, (w + 1) % r as usize)
}

/// Milliseconds between two timestamps; `None` for an inverted span or a bad timestamp period.
pub fn ticks_to_ms(begin: u64, end: u64, period_ns: f32) -> Option<f64> {
    if end < begin || !period_ns.is_finite() || period_ns <= 0.0 {
        return None;
    }
    Some((end - begin) as f64 * period_ns as f64 * 1e-6)
}

/// (cull_ms, draw_ms) from `[cull_begin, cull_end, draw_begin, draw_end]`; `None` when any span is invalid.
pub fn stage_ms(t: [u64; 4], period_ns: f32) -> Option<(f64, f64)> {
    Some((ticks_to_ms(t[0], t[1], period_ns)?, ticks_to_ms(t[2], t[3], period_ns)?))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slot {
    Idle,
    Submitted,
    Mapping,
}

/// The slot bookkeeping of `GpuTimer` without the GPU objects.
#[derive(Debug)]
pub struct Ring {
    state: [Slot; RING],
    frame: u64,
    cur: Option<usize>,
}

impl Default for Ring {
    fn default() -> Self {
        Ring { state: [Slot::Idle; RING], frame: 0, cur: None }
    }
}

impl Ring {
    /// This frame's write slot; `None` (no timing this frame) while it is still in flight.
    pub fn begin_frame(&mut self) -> Option<usize> {
        let (w, _) = ring_slot(self.frame, RING);
        self.cur = (self.state[w] == Slot::Idle).then_some(w);
        self.cur
    }

    /// After the submit: marks this frame's slot submitted, advances the frame and returns the slot to start mapping
    /// (the oldest one, when it was submitted).
    pub fn after_submit(&mut self) -> Option<usize> {
        if let Some(w) = self.cur.take() {
            self.state[w] = Slot::Submitted;
        }
        let (_, r) = ring_slot(self.frame, RING);
        let map = (self.state[r] == Slot::Submitted).then_some(r);
        if let Some(r) = map {
            self.state[r] = Slot::Mapping;
        }
        self.frame += 1;
        map
    }

    /// A map callback finished (`ok` or failed): the slot is free again.
    pub fn finish(&mut self, slot: usize) {
        if self.state.get(slot) == Some(&Slot::Mapping) {
            self.state[slot] = Slot::Idle;
        }
    }

    pub fn state(&self, slot: usize) -> Option<Slot> {
        self.state.get(slot).copied()
    }
}

/// Frame time and frame rate averaged over the last `cap` frames (for the Infinimesh header stats).
#[derive(Debug, Clone)]
pub struct FrameWindow {
    ms: Vec<f64>,
    cap: usize,
    next: usize,
}

impl FrameWindow {
    pub fn new(cap: usize) -> Self {
        FrameWindow { ms: Vec::new(), cap: cap.max(1), next: 0 }
    }

    /// Records one frame time; NaN, infinite and negative values are ignored.
    pub fn push(&mut self, ms: f64) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        if self.ms.len() < self.cap {
            self.ms.push(ms);
        } else {
            self.ms[self.next] = ms;
        }
        self.next = (self.next + 1) % self.cap;
    }

    pub fn mean_ms(&self) -> Option<f64> {
        (!self.ms.is_empty()).then(|| self.ms.iter().sum::<f64>() / self.ms.len() as f64)
    }

    /// Frames per second of the mean; `None` when empty or the mean is 0.
    pub fn fps(&self) -> Option<f64> {
        self.mean_ms().filter(|&m| m > 0.0).map(|m| 1000.0 / m)
    }
}

/// HUD text of the GPU time: `n/a` when the adapter has no timestamps or nothing was read back yet.
pub fn gpu_text(last: Option<(f64, f64)>) -> String {
    match last {
        Some((c, d)) => format!("gpu cull {c:.2} draw {d:.2} ms"),
        None => "gpu n/a".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_slot_cycles_and_read_never_equals_write() {
        for ring in [2usize, 3, 4, 7] {
            for f in 0..(ring as u64 * 5) {
                let (w, r) = ring_slot(f, ring);
                assert!(w < ring && r < ring && w != r);
                assert_eq!(w, (f % ring as u64) as usize);
            }
        }
        assert_eq!(ring_slot(5, 0), ring_slot(5, 2));
        assert_ne!(ring_slot(u64::MAX, 3).0, ring_slot(u64::MAX, 3).1);
    }

    #[test]
    fn tick_conversion_cases() {
        assert_eq!(ticks_to_ms(0, 1000, 1.0), Some(0.001));
        assert!((ticks_to_ms(0, 1_000_000, 52.0).unwrap() - 52.0).abs() < 1e-9);
        assert_eq!(ticks_to_ms(9, 5, 1.0), None);
        for bad in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
            assert_eq!(ticks_to_ms(0, 10, bad), None);
        }
        let (c, d) = stage_ms([0, 1_000_000, 10, 2_000_010], 1.0).unwrap();
        assert!((c - 1.0).abs() < 1e-9 && (d - 2.0).abs() < 1e-9);
        assert_eq!(stage_ms([0, 1, 9, 5], 1.0), None);
    }

    #[test]
    fn the_ring_never_blocks_and_skips_a_busy_slot() {
        let mut r = Ring::default();
        let mut mapped = Vec::new();
        /* Frames 0..3: every slot is written; mapping starts once the oldest is submitted. */
        for _ in 0..6 {
            let w = r.begin_frame();
            if let Some(m) = r.after_submit() {
                mapped.push(m);
            }
            let _ = w;
        }
        assert!(!mapped.is_empty());
        /* While no map callback finishes, the write slot of a frame is busy and timing is skipped, never waited for. */
        let mut skipped = 0;
        for _ in 0..6 {
            if r.begin_frame().is_none() {
                skipped += 1;
            }
            r.after_submit();
        }
        assert!(skipped > 0);
        for s in 0..RING {
            r.finish(s);
        }
        assert!((0..RING).all(|s| r.state(s) != Some(Slot::Mapping)));
        assert_eq!(r.state(RING), None);
    }

    #[test]
    fn a_finished_slot_can_be_written_again() {
        let mut r = Ring::default();
        assert_eq!(r.begin_frame(), Some(0));
        assert_eq!(r.after_submit(), None, "oldest slot (1) was never submitted");
        assert_eq!(r.begin_frame(), Some(1));
        assert_eq!(r.after_submit(), None);
        assert_eq!(r.begin_frame(), Some(2));
        assert_eq!(r.after_submit(), Some(0), "slot 0 starts mapping");
        r.finish(0);
        assert_eq!(r.begin_frame(), Some(0));
    }

    #[test]
    fn window_averages_the_last_frames_and_ignores_bad_values() {
        let mut w = FrameWindow::new(3);
        assert_eq!((w.mean_ms(), w.fps()), (None, None));
        for ms in [1.0, 2.0, 3.0, f64::NAN, -1.0, 6.0] {
            w.push(ms);
        }
        assert!((w.mean_ms().unwrap() - 11.0 / 3.0).abs() < 1e-12, "{:?}", w.mean_ms());
        let mut z = FrameWindow::new(0);
        z.push(0.0);
        assert_eq!(z.fps(), None);
        z.push(1.0);
        assert_eq!(z.fps(), Some(1000.0));
    }

    #[test]
    fn hud_text_says_na_without_timestamps() {
        assert_eq!(gpu_text(None), "gpu n/a");
        assert_eq!(gpu_text(Some((0.5, 1.25))), "gpu cull 0.50 draw 1.25 ms");
    }
}
