//! Nominal polygon counts of an Infinimesh model: `patches * 2 * 4^level` triangles, kept in u128 so that
//! trillions (and far beyond) never overflow. Nothing this large is stored; it only feeds statistics.

/// Triangles of `patches` quad patches each subdivided to `level` (4^level quads per patch, 2 triangles per quad).
/// Saturates at `u128::MAX` instead of wrapping.
pub fn nominal_tris(patches: u64, level: u32) -> u128 {
    let quads_per_patch = 1u128.checked_shl(level.saturating_mul(2)).unwrap_or(u128::MAX);
    (patches as u128).saturating_mul(quads_per_patch).saturating_mul(2)
}

/// `1234` -> `1.2K`, `1.29e14` -> `129.0T`; units K, M, B, T, Q (quadrillion), then plain digits beyond.
pub fn format_count(n: u128) -> String {
    const UNITS: [(u128, &str); 5] = [(1_000_000_000_000_000, "Q"), (1_000_000_000_000, "T"), (1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    for (scale, unit) in UNITS {
        if n >= scale {
            if n / scale >= 1_000_000 {
                return n.to_string();
            }
            return format!("{:.1}{unit}", (n / (scale / 10)) as f64 / 10.0);
        }
    }
    n.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_hundred_forty_thousand_patches_at_level_14_are_about_129_trillion() {
        let t = nominal_tris(240_000, 14);
        assert_eq!(t, 240_000u128 * 2 * 4u128.pow(14));
        assert_eq!(format_count(t), "128.8T");
        assert!(t > 128_000_000_000_000 && t < 130_000_000_000_000);
    }

    #[test]
    fn level_24_and_absurd_levels_do_not_overflow() {
        assert_eq!(nominal_tris(1, 24), 2 * 4u128.pow(24));
        assert_eq!(nominal_tris(u64::MAX, 63), u128::MAX, "saturates");
        assert_eq!(nominal_tris(5, 200), u128::MAX);
        assert_eq!(nominal_tris(0, 200), 0);
    }

    #[test]
    fn formatting_uses_one_decimal_and_the_right_unit() {
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_234), "1.2K");
        assert_eq!(format_count(3_000_000), "3.0M");
        assert_eq!(format_count(129_000_000_000_000), "129.0T");
        assert_eq!(format_count(2_500_000_000_000_000), "2.5Q");
        assert_eq!(format_count(u128::MAX), u128::MAX.to_string());
    }
}
