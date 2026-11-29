//! EEVEE sampling patterns (source/blender/draw/engines/eevee/eevee_sampling.cc: `Sampling::sample_ball`,
//! `sample_disk`, `sample_hemisphere`, `sample_sphere`, `sample_spiral`). All inputs are in `[0, 1)`.

use std::f64::consts::PI;

fn safe_sqrt(x: f32) -> f32 {
    x.max(0.0).sqrt()
}

/// Angle `v * 2 * pi` (computed in double like `rand.y * 2.0f * M_PI`).
fn omega(v: f32) -> f32 {
    (v as f64 * 2.0 * PI) as f32
}

/// Point inside the unit ball.
pub fn sample_ball(rand: [f32; 3]) -> [f32; 3] {
    let z = rand[0] * 2.0 - 1.0; /* cos theta */
    let r = safe_sqrt(1.0 - z * z); /* sin theta */
    let w = omega(rand[1]);
    let scale = rand[2].sqrt().sqrt();
    [r * w.cos() * scale, r * w.sin() * scale, z * scale]
}

/// Point inside the unit disk.
pub fn sample_disk(rand: [f32; 2]) -> [f32; 2] {
    let w = omega(rand[1]);
    let r = rand[0].sqrt();
    [r * w.cos(), r * w.sin()]
}

/// Point on the unit hemisphere (`z >= 0`).
pub fn sample_hemisphere(rand: [f32; 2]) -> [f32; 3] {
    let w = omega(rand[1]);
    let cos_theta = rand[0];
    let sin_theta = safe_sqrt(1.0 - cos_theta * cos_theta);
    [sin_theta * w.cos(), sin_theta * w.sin(), cos_theta]
}

/// Point on the unit sphere.
pub fn sample_sphere(rand: [f32; 2]) -> [f32; 3] {
    let w = omega(rand[1]);
    let cos_theta = rand[0] * 2.0 - 1.0;
    let sin_theta = safe_sqrt(1.0 - cos_theta * cos_theta);
    [sin_theta * w.cos(), sin_theta * w.sin(), cos_theta]
}

/// Fibonacci spiral point inside the unit disk with a random rotation.
pub fn sample_spiral(rand: [f32; 2]) -> [f32; 2] {
    let mut w = 4.0 * PI * (1.0 + (5.0f32).sqrt() as f64) * rand[0] as f64;
    let r = rand[0].sqrt();
    w += rand[1] as f64 * 2.0 * PI;
    let w = w as f32;
    [r * w.cos(), r * w.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> impl Iterator<Item = (f32, f32, f32)> {
        (0..10).flat_map(|i| (0..10).flat_map(move |j| (0..10).map(move |k| (i as f32 / 10.0, j as f32 / 10.0, k as f32 / 10.0))))
    }

    fn len3(v: [f32; 3]) -> f32 {
        (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
    }

    #[test]
    fn ball_and_disk_stay_inside_the_unit_shape() {
        for (a, b, c) in grid() {
            assert!(len3(sample_ball([a, b, c])) <= 1.0 + 1e-5);
            let d = sample_disk([a, b]);
            assert!((d[0] * d[0] + d[1] * d[1]).sqrt() <= 1.0 + 1e-5);
            let s = sample_spiral([a, b]);
            assert!((s[0] * s[0] + s[1] * s[1]).sqrt() <= 1.0 + 1e-5);
        }
    }

    #[test]
    fn hemisphere_and_sphere_are_unit_vectors() {
        for (a, b, _) in grid() {
            let h = sample_hemisphere([a, b]);
            assert!((len3(h) - 1.0).abs() < 1e-5 && h[2] >= 0.0);
            assert!((len3(sample_sphere([a, b])) - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn corner_inputs_give_the_expected_vectors() {
        assert_eq!(sample_hemisphere([1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(sample_sphere([0.0, 0.0]), [0.0, 0.0, -1.0]);
        assert_eq!(sample_sphere([1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(sample_disk([0.0, 0.3]), [0.0, 0.0]);
        let d = sample_disk([1.0, 0.0]);
        assert!((d[0] - 1.0).abs() < 1e-6 && d[1].abs() < 1e-6);
        assert_eq!(sample_ball([0.5, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        assert_eq!(sample_spiral([0.0, 0.0]), [0.0, 0.0]);
    }
}
