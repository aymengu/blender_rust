//! Gamma shader node (`node_shader_gamma.cc`): `rgb = safe_pow(rgb, gamma)`, alpha unchanged. Gamma socket
//! default 1, range 0.001..10. `safe_powf` is `math_base_safe_inline.cc:61`.

pub const GAMMA_DEFAULT: f32 = 1.0;
pub const GAMMA_MIN: f32 = 0.001;
pub const GAMMA_MAX: f32 = 10.0;

/// `safe_powf()`: 0 for a negative base with a non-integer exponent instead of NaN.
pub fn safe_powf(base: f32, exponent: f32) -> f32 {
    if base < 0.0 && exponent != (exponent as i32) as f32 {
        return 0.0;
    }
    base.powf(exponent)
}

/// The Color output for an RGBA input.
pub fn gamma(color: [f32; 4], gamma: f32) -> [f32; 4] {
    [safe_powf(color[0], gamma), safe_powf(color[1], gamma), safe_powf(color[2], gamma), color[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_one_is_identity_and_two_squares() {
        let c = [0.25, 0.5, 1.0, 0.3];
        assert_eq!(gamma(c, GAMMA_DEFAULT), c);
        assert_eq!(gamma(c, 2.0), [0.0625, 0.25, 1.0, 0.3]);
    }

    #[test]
    fn alpha_is_kept_and_negative_channels_are_safe() {
        let out = gamma([-0.5, -2.0, 0.0, 0.7], 0.5);
        assert_eq!(out, [0.0, 0.0, 0.0, 0.7]);
        assert_eq!(safe_powf(-2.0, 2.0), 4.0);
        assert!(out.iter().all(|v| !v.is_nan()));
    }
}
