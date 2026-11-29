//! Port of the disk, hemisphere, sphere and cone mappings of `intern/cycles/kernel/sample/mapping.h`, with the
//! helpers they use from `intern/cycles/util/math_float3.h` (`make_orthonormals`, `precise_angle`) and
//! `math_base.h` (`sin_from_cos`, `one_minus_cos`). Pure math on `[f32; N]`, no GPU.
//! `polar_to_cartesian(r, phi)` is `(r cos phi, r sin phi)`; its definition is not in the util headers searched,
//! the formula is taken from its use in `sample_uniform_sphere`.

use crate::math_base_safe::safe_sqrtf;
use std::f32::consts::{FRAC_1_PI, FRAC_PI_2, FRAC_PI_4, PI};

const M_1_2PI_F: f32 = 0.5 * FRAC_1_PI;
const M_2PI_F: f32 = 2.0 * PI;

type V2 = [f32; 2];
type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len_squared(a: V3) -> f32 {
    dot(a, a)
}
fn len(a: V3) -> f32 {
    len_squared(a).sqrt()
}
fn normalize(a: V3) -> V3 {
    let l = len(a);
    [a[0] / l, a[1] / l, a[2] / l]
}
/// `safe_normalize`: the zero vector stays zero.
fn safe_normalize(a: V3) -> V3 {
    let l = len(a);
    if l == 0.0 { [0.0; 3] } else { [a[0] / l, a[1] / l, a[2] / l] }
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
/// `x * t + y * b + z * n`.
fn combine(x: f32, t: V3, y: f32, b: V3, z: f32, n: V3) -> V3 {
    [x * t[0] + y * b[0] + z * n[0], x * t[1] + y * b[1] + z * n[1], x * t[2] + y * b[2] + z * n[2]]
}

fn polar_to_cartesian(r: f32, phi: f32) -> V2 {
    [r * phi.cos(), r * phi.sin()]
}

/// `sin_from_cos`.
pub fn sin_from_cos(c: f32) -> f32 {
    safe_sqrtf(1.0 - c * c)
}

/// `one_minus_cos`: second-order Taylor expansion at small angles.
pub fn one_minus_cos(angle: f32) -> f32 {
    if angle > 0.02 { 1.0 - angle.cos() } else { 0.5 * angle * angle }
}

/// `precise_angle`: angle between `a` and `b` ("Mangled Angles", Kahan).
pub fn precise_angle(a: V3, b: V3) -> f32 {
    2.0 * len(sub(a, b)).atan2(len(add(a, b)))
}

/// `make_orthonormals`: tangent and bitangent of the unit normal `n`.
pub fn make_orthonormals(n: V3) -> (V3, V3) {
    let a = if n[0] != n[1] || n[0] != n[2] {
        [n[2] - n[1], n[0] - n[2], n[1] - n[0]]
    } else {
        [n[2] - n[1], n[0] + n[2], -n[1] - n[0]]
    };
    let a = normalize(a);
    (a, cross(n, a))
}

/// `make_orthonormals_tangent`: orthogonal tangent and bitangent from a normal and a tangent that may not be orthogonal.
pub fn make_orthonormals_tangent(n: V3, t: V3) -> (V3, V3) {
    let b = normalize(cross(n, t));
    (cross(b, n), b)
}

/// `make_orthonormals_safe_tangent`: falls back to `make_orthonormals` when the tangent is parallel to the normal.
pub fn make_orthonormals_safe_tangent(n: V3, t: V3) -> (V3, V3) {
    let b = safe_normalize(cross(n, t));
    if len_squared(b) < 0.99 {
        make_orthonormals(n)
    } else {
        (cross(b, n), b)
    }
}

/// `sample_uniform_disk`: concentric mapping of `[0, 1]^2` onto the unit disk.
pub fn sample_uniform_disk(rand: V2) -> V2 {
    let a = 2.0 * rand[0] - 1.0;
    let b = 2.0 * rand[1] - 1.0;
    if a == 0.0 && b == 0.0 {
        return [0.0, 0.0];
    }
    let (r, phi) = if a * a > b * b { (a, FRAC_PI_4 * (b / a)) } else { (b, FRAC_PI_2 - FRAC_PI_4 * (a / b)) };
    polar_to_cartesian(r, phi)
}

/// `sample_cos_hemisphere`: direction and pdf.
pub fn sample_cos_hemisphere(n: V3, rand_in: V2) -> (V3, f32) {
    let rand = sample_uniform_disk(rand_in);
    let costheta = safe_sqrtf(1.0 - (rand[0] * rand[0] + rand[1] * rand[1]));
    let (t, b) = make_orthonormals(n);
    (combine(rand[0], t, rand[1], b, costheta, n), costheta * FRAC_1_PI)
}

/// `pdf_cos_hemisphere`.
pub fn pdf_cos_hemisphere(n: V3, d: V3) -> f32 {
    let cos_theta = dot(n, d);
    if cos_theta > 0.0 { cos_theta * FRAC_1_PI } else { 0.0 }
}

/// `sample_uniform_hemisphere`: direction and pdf.
pub fn sample_uniform_hemisphere(n: V3, rand: V2) -> (V3, f32) {
    let xy = sample_uniform_disk(rand);
    let z = 1.0 - (xy[0] * xy[0] + xy[1] * xy[1]);
    let s = safe_sqrtf(z + 1.0);
    let (t, b) = make_orthonormals(n);
    (combine(xy[0] * s, t, xy[1] * s, b, z, n), M_1_2PI_F)
}

/// `pdf_uniform_cone`.
pub fn pdf_uniform_cone(n: V3, d: V3, angle: f32) -> f32 {
    if precise_angle(n, d) < angle { M_1_2PI_F / one_minus_cos(angle) } else { 0.0 }
}

/// `sample_uniform_cone`: `(direction, cos_theta, pdf)`; `one_minus_cos_angle` is `1 - cos(angle)`.
pub fn sample_uniform_cone(n: V3, one_minus_cos_angle: f32, rand: V2) -> (V3, f32, f32) {
    if one_minus_cos_angle > 0.0 {
        let mut xy = sample_uniform_disk(rand);
        let r2 = xy[0] * xy[0] + xy[1] * xy[1];
        let cos_theta = 1.0 - r2 * one_minus_cos_angle;
        let k = safe_sqrtf(one_minus_cos_angle * (2.0 - one_minus_cos_angle * r2));
        xy = [xy[0] * k, xy[1] * k];
        let pdf = M_1_2PI_F / one_minus_cos_angle;
        let (t, b) = make_orthonormals(n);
        return (combine(xy[0], t, xy[1], b, cos_theta, n), cos_theta, pdf);
    }
    (n, 1.0, 1.0)
}

/// `sample_uniform_sphere`.
pub fn sample_uniform_sphere(rand: V2) -> V3 {
    let z = 1.0 - 2.0 * rand[0];
    let r = sin_from_cos(z);
    let phi = M_2PI_F * rand[1];
    let xy = polar_to_cartesian(r, phi);
    [xy[0], xy[1], z]
}

/// `regular_polygon_sample`: point in the unit regular polygon with `corners` corners, turned by `rotation`.
pub fn regular_polygon_sample(corners: f32, rotation: f32, rand: V2) -> V2 {
    let mut u = rand[0];
    let mut v = rand[1];
    /* sample corner number and reuse u */
    let corner = (u * corners).floor();
    u = u * corners - corner;
    /* uniform sampled triangle weights */
    u = u.sqrt();
    v *= u;
    u = 1.0 - u;
    /* point in triangle */
    let angle = PI / corners;
    let p = [(u + v) * angle.cos(), (u - v) * angle.sin()];
    /* rotate */
    let rotation = rotation + corner * 2.0 * angle;
    let (cr, sr) = (rotation.cos(), rotation.sin());
    [cr * p[0] - sr * p[1], sr * p[0] + cr * p[1]]
}

/// `sample_geometric_distribution`: `(x, pmf)` for `p(x) = r (1 - r)^x`, truncated at `cut_off` (`i32::MAX` for none).
pub fn sample_geometric_distribution(rand: f32, r: f32, cut_off: i32) -> (i32, f32) {
    let n = ((rand.ln() / (1.0 - r).ln()).floor() as i32).min(cut_off);
    let pmf = if n == cut_off { (1.0 - r).powf(n as f32) } else { r * (1.0 - r).powf(n as f32) };
    (n, pmf)
}

/// `sample_exponential_distribution`: `p(x) = lambda exp(-lambda x)`.
pub fn sample_exponential_distribution(rand: f32, lambda: f32) -> f32 {
    -(1.0 - rand).ln() / lambda
}

/// Bounded `sample_exponential_distribution` over `t = (min, max)`; the sample lies in `[min, max]`.
pub fn sample_exponential_distribution_bounded(rand: f32, lambda: f32, t: (f32, f32)) -> f32 {
    let attenuation = 1.0 - (lambda * (t.0 - t.1)).exp();
    (t.0 - (1.0 - rand * attenuation).ln() / lambda).clamp(t.0, t.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: V3 = [0.0, 0.0, 1.0];

    /// Stratified `[0, 1)^2` grid of `n * n` points.
    fn grid(n: usize) -> impl Iterator<Item = V2> {
        (0..n * n).map(move |i| [((i % n) as f32 + 0.5) / n as f32, ((i / n) as f32 + 0.5) / n as f32])
    }

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn disk_samples_lie_inside_the_unit_disk() {
        for r in grid(40) {
            let p = sample_uniform_disk(r);
            assert!(p[0] * p[0] + p[1] * p[1] <= 1.0 + 1e-5);
        }
        assert_eq!(sample_uniform_disk([0.5, 0.5]), [0.0, 0.0]);
    }

    #[test]
    fn hemisphere_samples_are_unit_and_above_the_horizon() {
        for n in [N, normalize([1.0, 2.0, -0.5])] {
            for r in grid(30) {
                for (d, _) in [sample_cos_hemisphere(n, r), sample_uniform_hemisphere(n, r)] {
                    assert!(near(len(d), 1.0, 1e-4));
                    assert!(dot(d, n) >= -1e-4);
                }
            }
        }
    }

    #[test]
    fn cos_hemisphere_pdf_matches_and_integrates() {
        let (mut sum, mut count) = (0.0, 0.0);
        for r in grid(64) {
            let (d, pdf) = sample_cos_hemisphere(N, r);
            assert!(near(pdf, pdf_cos_hemisphere(N, d), 1e-4));
            if pdf > 1e-6 {
                sum += dot(N, d) / pdf; // estimates the integral of cos over the hemisphere (pi)
                count += 1.0;
            }
        }
        assert!(near(sum / count, PI, 0.03));
        assert_eq!(pdf_cos_hemisphere(N, [0.0, 0.0, -1.0]), 0.0);
    }

    #[test]
    fn uniform_hemisphere_pdf_is_one_over_two_pi() {
        let (_, pdf) = sample_uniform_hemisphere(N, [0.3, 0.8]);
        assert!(near(pdf, 1.0 / (2.0 * PI), 1e-6));
    }

    #[test]
    fn cone_samples_stay_inside_the_cone() {
        let angle = 0.6_f32;
        let omc = one_minus_cos(angle);
        let n = normalize([0.3, -0.4, 0.8]);
        let (mut inv_pdf, mut count) = (0.0, 0.0);
        for r in grid(40) {
            let (d, cos_theta, pdf) = sample_uniform_cone(n, omc, r);
            assert!(near(len(d), 1.0, 1e-4));
            assert!(precise_angle(n, d) <= angle + 1e-3);
            assert!(near(cos_theta, dot(n, d), 1e-3));
            assert!(near(pdf, pdf_uniform_cone(n, d, angle + 1e-3) * (one_minus_cos(angle + 1e-3) / omc), 1e-2));
            inv_pdf += 1.0 / pdf;
            count += 1.0;
        }
        assert!(near(inv_pdf / count, 2.0 * PI * omc, 1e-4));
        assert_eq!(sample_uniform_cone(n, 0.0, [0.2, 0.9]), (n, 1.0, 1.0));
        assert_eq!(pdf_uniform_cone(N, [1.0, 0.0, 0.0], 0.5), 0.0);
    }

    #[test]
    fn sphere_samples_are_unit_and_cover_both_poles() {
        for r in grid(30) {
            assert!(near(len(sample_uniform_sphere(r)), 1.0, 1e-4));
        }
        assert!(near(sample_uniform_sphere([0.0, 0.3])[2], 1.0, 1e-6));
        assert!(near(sample_uniform_sphere([1.0, 0.3])[2], -1.0, 1e-6));
    }

    #[test]
    fn orthonormal_frames_are_orthonormal() {
        for n in [N, normalize([1.0, 1.0, 1.0]), normalize([-0.2, 0.9, 0.1])] {
            let (a, b) = make_orthonormals(n);
            assert!(near(len(a), 1.0, 1e-5) && near(len(b), 1.0, 1e-5));
            assert!(dot(a, n).abs() < 1e-5 && dot(b, n).abs() < 1e-5 && dot(a, b).abs() < 1e-5);
        }
        let (a, b) = make_orthonormals_tangent(N, [1.0, 0.0, 0.3]);
        assert!(near(dot(a, N), 0.0, 1e-5) && near(dot(a, b), 0.0, 1e-5));
        // tangent parallel to the normal falls back to `make_orthonormals`
        assert_eq!(make_orthonormals_safe_tangent(N, N), make_orthonormals(N));
    }

    #[test]
    fn angle_helpers() {
        assert!(near(precise_angle([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), FRAC_PI_2, 1e-6));
        assert!(near(one_minus_cos(0.01), 0.5e-4, 1e-9));
        assert!(near(one_minus_cos(1.0), 1.0 - 1.0_f32.cos(), 1e-6));
        assert!(near(sin_from_cos(0.6), 0.8, 1e-6));
    }

    #[test]
    fn polygon_samples_lie_inside_the_polygon() {
        for corners in [3.0_f32, 4.0, 5.0, 8.0] {
            let a = PI / corners;
            for rotation in [0.0_f32, 0.7] {
                for r in grid(30) {
                    let p = regular_polygon_sample(corners, rotation, r);
                    for k in 0..corners as i32 {
                        let t = rotation + 2.0 * a * k as f32;
                        assert!(p[0] * t.cos() + p[1] * t.sin() <= a.cos() + 1e-4);
                    }
                }
            }
        }
        // rand (0, 0) hits the shared vertex at radius 1
        let p = regular_polygon_sample(4.0, 0.0, [0.0, 0.0]);
        assert!(near((p[0] * p[0] + p[1] * p[1]).sqrt(), 1.0, 1e-5));
    }

    #[test]
    fn geometric_distribution_matches_the_closed_form() {
        assert_eq!(sample_geometric_distribution(0.5, 0.5, i32::MAX), (1, 0.25));
        assert_eq!(sample_geometric_distribution(0.9, 0.5, i32::MAX), (0, 0.5));
        let (n, pmf) = sample_geometric_distribution(0.01, 0.5, 3);
        assert_eq!(n, 3);
        assert!(near(pmf, 0.125, 1e-6));
    }

    #[test]
    fn exponential_distribution_is_monotonic_from_zero() {
        assert!(near(sample_exponential_distribution(0.0, 2.0), 0.0, 1e-7));
        assert!(near(sample_exponential_distribution(0.5, 2.0), std::f32::consts::LN_2 / 2.0, 1e-6));
        let mut last = -1.0;
        for i in 0..10 {
            let x = sample_exponential_distribution(i as f32 / 10.0, 1.5);
            assert!(x > last);
            last = x;
        }
    }

    #[test]
    fn bounded_exponential_stays_in_the_interval() {
        let t = (0.5, 3.0);
        assert!(near(sample_exponential_distribution_bounded(0.0, 1.0, t), 0.5, 1e-6));
        assert!(near(sample_exponential_distribution_bounded(1.0, 1.0, t), 3.0, 1e-5));
        for i in 0..=20 {
            let x = sample_exponential_distribution_bounded(i as f32 / 20.0, 1.0, t);
            assert!((0.5..=3.0).contains(&x));
        }
    }
}
