//! Frame-time governor for the Infinimesh quad budget: shrink quickly when a frame is over its time target, grow
//! slowly when there is headroom, always in powers of two so that the refinement level does not churn.

/// Fraction of the target below which a frame counts as having headroom to grow.
pub const HEADROOM: f32 = 0.6;

/// Next quad budget for the last frame time. Over `target_ms` it halves; below `HEADROOM * target_ms` it doubles;
/// in between it holds. The result is a power of two inside `min..=cap` (`cap` itself when it is no power of two).
/// A non-finite or non-positive `frame_ms` holds the current budget.
pub fn next_budget(current: usize, frame_ms: f32, target_ms: f32, min: usize, cap: usize) -> usize {
    let cap = cap.max(min.max(1));
    let cur = current.clamp(min.max(1), cap);
    if !frame_ms.is_finite() || frame_ms <= 0.0 || !(target_ms > 0.0) {
        return cur;
    }
    let want = if frame_ms > target_ms {
        cur / 2
    } else if frame_ms < target_ms * HEADROOM {
        cur.saturating_mul(2)
    } else {
        cur
    };
    want.clamp(min.max(1), cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_target_halves_and_headroom_doubles() {
        assert_eq!(next_budget(4096, 20.0, 1.0, 64, 1 << 20), 2048);
        assert_eq!(next_budget(4096, 0.2, 1.0, 64, 1 << 20), 8192);
    }

    #[test]
    fn near_the_target_holds() {
        assert_eq!(next_budget(4096, 0.9, 1.0, 64, 1 << 20), 4096);
        assert_eq!(next_budget(4096, 1.0, 1.0, 64, 1 << 20), 4096);
    }

    #[test]
    fn stays_within_min_and_cap() {
        assert_eq!(next_budget(64, 50.0, 1.0, 64, 1 << 20), 64);
        assert_eq!(next_budget(1 << 20, 0.1, 1.0, 64, 1 << 20), 1 << 20);
        assert_eq!(next_budget(1 << 19, 0.1, 1.0, 64, 600_000), 600_000);
    }

    #[test]
    fn bad_input_holds_and_converges() {
        assert_eq!(next_budget(512, f32::NAN, 1.0, 64, 4096), 512);
        assert_eq!(next_budget(512, -1.0, 1.0, 64, 4096), 512);
        assert_eq!(next_budget(512, 1.0, 0.0, 64, 4096), 512);
        let (mut b, mut steps) = (1 << 20, 0);
        while b > 64 && steps < 40 { b = next_budget(b, 10.0, 1.0, 64, 1 << 20); steps += 1; }
        assert_eq!(b, 64);
        assert!(steps <= 14);
    }
}
