//! Port of `randomize_rotation` (rng variant) from grease_pencil_randomize.cc.
//! `BKE_curvemapping_evaluateF(curve_rand_uv, 0, pressure)` is passed in as a closure.
#![allow(dead_code)]

use crate::bli_rand::Rng;

pub const GP_BRUSH_GROUP_RANDOM: u32 = 1 << 12;
pub const GP_BRUSH_USE_UV_AT_STROKE: u32 = 1 << 5;
pub const GP_BRUSH_USE_UV_RAND_PRESS: u32 = 1 << 11;

/// The fields of `BrushGpencilSettings` this function reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct RotationSettings {
    pub flag: u32,
    pub flag2: u32,
    pub uv_random: f32,
}

pub fn randomize_rotation(
    settings: &RotationSettings,
    rng: &mut Rng,
    stroke_factor: f32,
    pressure: f32,
    curve_rand_uv: impl Fn(f32) -> f32,
) -> f32 {
    let use_random = settings.flag & GP_BRUSH_GROUP_RANDOM != 0;
    if !use_random || !(settings.uv_random > 0.0) {
        return 0.0;
    }
    let mut random_factor = if settings.flag2 & GP_BRUSH_USE_UV_AT_STROKE == 0 {
        rng.get_float() * 2.0 - 1.0
    } else {
        stroke_factor
    };
    if settings.flag2 & GP_BRUSH_USE_UV_RAND_PRESS != 0 {
        random_factor *= curve_rand_uv(pressure);
    }
    let random_rotation = random_factor * std::f32::consts::PI;
    settings.uv_random * random_rotation
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(flag: u32, flag2: u32, uv: f32) -> RotationSettings {
        RotationSettings { flag, flag2, uv_random: uv }
    }

    #[test]
    fn disabled_returns_zero_and_does_not_consume_rng() {
        let mut a = Rng::new(1);
        let mut b = Rng::new(1);
        assert_eq!(randomize_rotation(&s(0, 0, 1.0), &mut a, 0.5, 1.0, |p| p), 0.0);
        assert_eq!(randomize_rotation(&s(GP_BRUSH_GROUP_RANDOM, 0, 0.0), &mut a, 0.5, 1.0, |p| p), 0.0);
        assert_eq!(a.get_float(), b.get_float());
    }

    #[test]
    fn uv_random_scales_rng_rotation() {
        let (mut a, mut b) = (Rng::new(5), Rng::new(5));
        let full = randomize_rotation(&s(GP_BRUSH_GROUP_RANDOM, 0, 1.0), &mut a, 0.0, 1.0, |p| p);
        let half = randomize_rotation(&s(GP_BRUSH_GROUP_RANDOM, 0, 0.5), &mut b, 0.0, 1.0, |p| p);
        assert!(full.abs() <= std::f32::consts::PI);
        assert!((half - full * 0.5).abs() < 1e-6);
    }

    #[test]
    fn at_stroke_uses_stroke_factor_and_pressure_curve() {
        let mut r = Rng::new(3);
        let v = randomize_rotation(&s(GP_BRUSH_GROUP_RANDOM, GP_BRUSH_USE_UV_AT_STROKE, 1.0), &mut r, 0.5, 1.0, |p| p);
        assert!((v - 0.5 * std::f32::consts::PI).abs() < 1e-6);
        let f2 = GP_BRUSH_USE_UV_AT_STROKE | GP_BRUSH_USE_UV_RAND_PRESS;
        let v = randomize_rotation(&s(GP_BRUSH_GROUP_RANDOM, f2, 1.0), &mut r, 0.5, 0.5, |p| p);
        assert!((v - 0.25 * std::f32::consts::PI).abs() < 1e-6);
    }
}
