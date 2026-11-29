//! Port of the equirectangular and central cylindrical mappings of `intern/cycles/kernel/camera/projection.h`
//! (the `dual` autodiff overloads are not ported). Pure math on `[f32; N]`, no GPU.
//! `spherical_to_direction(theta, phi)` is `(sin t cos p, sin t sin p, cos t)` and `inverse_lerp(a, b, x)` is
//! `(x - a) / (b - a)`; neither definition was found in the util headers searched, both are the standard forms.

use crate::math_base_safe::{safe_acosf, safe_divide};
use std::f32::consts::PI;

const M_2PI_F: f32 = 2.0 * PI;

/// Full sphere range `(-2pi, pi, -pi, pi)` used by `direction_to_equirectangular` and its inverse.
const FULL_RANGE: [f32; 4] = [-M_2PI_F, PI, -PI, PI];

fn spherical_to_direction(theta: f32, phi: f32) -> [f32; 3] {
    [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()]
}

fn inverse_lerp(a: f32, b: f32, x: f32) -> f32 {
    (x - a) / (b - a)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// `direction_to_equirectangular_range`: `(u, v)` of `dir` for `range = (phi scale, phi offset, theta scale, theta offset)`.
pub fn direction_to_equirectangular_range(dir: [f32; 3], range: [f32; 4]) -> [f32; 2] {
    if dir == [0.0; 3] {
        return [0.0, 0.0];
    }
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    let u = (dir[1].atan2(dir[0]) - range[1]) / range[0];
    let v = ((dir[2] / len).acos() - range[3]) / range[2];
    [u, v]
}

/// `equirectangular_range_to_direction`.
pub fn equirectangular_range_to_direction(u: f32, v: f32, range: [f32; 4]) -> [f32; 3] {
    spherical_to_direction(range[2] * v + range[3], range[0] * u + range[1])
}

/// `direction_to_equirectangular`.
pub fn direction_to_equirectangular(dir: [f32; 3]) -> [f32; 2] {
    direction_to_equirectangular_range(dir, FULL_RANGE)
}

/// `equirectangular_to_direction`.
pub fn equirectangular_to_direction(u: f32, v: f32) -> [f32; 3] {
    equirectangular_range_to_direction(u, v, FULL_RANGE)
}

/// `direction_to_central_cylindrical`: `range = (theta min, theta max, z min, z max)`.
pub fn direction_to_central_cylindrical(dir: [f32; 3], range: [f32; 4]) -> [f32; 2] {
    let z = dir[2] / (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
    let theta = dir[1].atan2(dir[0]);
    [inverse_lerp(range[0], range[1], theta), inverse_lerp(range[2], range[3], z)]
}

/// `central_cylindrical_to_direction` (the direction is not normalized, like Cycles).
pub fn central_cylindrical_to_direction(u: f32, v: f32, range: [f32; 4]) -> [f32; 3] {
    let theta = mix(range[0], range[1], u);
    [theta.cos(), theta.sin(), mix(range[2], range[3], v)]
}

/// `safe_normalize` of a 2D vector: the zero vector stays zero.
fn safe_normalize2(a: [f32; 2]) -> [f32; 2] {
    let l = (a[0] * a[0] + a[1] * a[1]).sqrt();
    if l == 0.0 { [0.0, 0.0] } else { [a[0] / l, a[1] / l] }
}

/// `fisheye_to_direction`: direction at angle `theta` from the +x axis, around it by the sign and size of `u / r`.
pub fn fisheye_to_direction(theta: f32, u: f32, v: f32, r: f32) -> [f32; 3] {
    let mut phi = safe_acosf(safe_divide(u, r));
    if v < 0.0 {
        phi = -phi;
    }
    [theta.cos(), -phi.cos() * theta.sin(), phi.sin() * theta.sin()]
}

/// `direction_to_fisheye_equidistant`.
pub fn direction_to_fisheye_equidistant(dir: [f32; 3], fov: f32) -> [f32; 2] {
    let r = (dir[1] * dir[1] + dir[2] * dir[2]).sqrt().atan2(dir[0]) / fov;
    let n = safe_normalize2([dir[1], dir[2]]);
    [0.5 - r * n[0], r * n[1] + 0.5]
}

/// `fisheye_equidistant_to_direction`: the zero vector outside the image circle.
pub fn fisheye_equidistant_to_direction(u: f32, v: f32, fov: f32) -> [f32; 3] {
    let u = (u - 0.5) * 2.0;
    let v = (v - 0.5) * 2.0;
    let r = (u * u + v * v).sqrt();
    if r > 1.0 {
        return [0.0; 3];
    }
    fisheye_to_direction(r * fov * 0.5, u, v, r)
}

/// `direction_to_fisheye_equisolid`.
pub fn direction_to_fisheye_equisolid(dir: [f32; 3], lens: f32, width: f32, height: f32) -> [f32; 2] {
    let theta = safe_acosf(dir[0]);
    let r = 2.0 * lens * (theta * 0.5).sin();
    let n = safe_normalize2([dir[1], dir[2]]);
    [0.5 - r * n[0] / width, r * n[1] / height + 0.5]
}

/// `fisheye_equisolid_to_direction`: the zero vector outside the image circle.
pub fn fisheye_equisolid_to_direction(u: f32, v: f32, lens: f32, fov: f32, width: f32, height: f32) -> [f32; 3] {
    let u = (u - 0.5) * width;
    let v = (v - 0.5) * height;
    let rmax = 2.0 * lens * (fov * 0.25).sin();
    let r = (u * u + v * v).sqrt();
    if r > rmax {
        return [0.0; 3];
    }
    let theta = 2.0 * (r / (2.0 * lens)).asin();
    fisheye_to_direction(theta, u, v, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near3(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
    }

    fn unit(v: [f32; 3]) -> [f32; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / l, v[1] / l, v[2] / l]
    }

    #[test]
    fn equirectangular_round_trips_over_the_sphere() {
        for i in 1..12 {
            for j in 1..12 {
                let d = equirectangular_to_direction(i as f32 / 12.0, j as f32 / 12.0);
                let uv = direction_to_equirectangular(d);
                assert!(near3(equirectangular_to_direction(uv[0], uv[1]), d, 1e-5));
            }
        }
    }

    #[test]
    fn equirectangular_known_directions() {
        // image centre: phi = -2pi * 0.5 + pi = 0, theta = -pi * 0.5 + pi = pi/2, so +x
        assert!(near3(equirectangular_to_direction(0.5, 0.5), [1.0, 0.0, 0.0], 1e-6));
        let uv = direction_to_equirectangular([1.0, 0.0, 0.0]);
        assert!((uv[0] - 0.5).abs() < 1e-6 && (uv[1] - 0.5).abs() < 1e-6);
        assert_eq!(direction_to_equirectangular([0.0; 3]), [0.0, 0.0]);
        // up is v = 0 (theta = 0 with range.w = pi, scale -pi)
        assert!(near3(equirectangular_to_direction(0.3, 1.0), [0.0, 0.0, 1.0], 1e-5));
    }

    #[test]
    fn equirectangular_round_trips_with_a_custom_range() {
        let range = [-PI, PI / 2.0, -PI / 2.0, PI / 2.0 + 0.2];
        for i in 1..8 {
            for j in 1..8 {
                let d = equirectangular_range_to_direction(i as f32 / 8.0, j as f32 / 8.0, range);
                let uv = direction_to_equirectangular_range(d, range);
                assert!((uv[0] - i as f32 / 8.0).abs() < 1e-4 && (uv[1] - j as f32 / 8.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn cylindrical_round_trips() {
        let range = [-PI / 2.0, PI / 2.0, -1.5, 1.5];
        for i in 1..8 {
            for j in 0..=8 {
                let (u, v) = (i as f32 / 8.0, j as f32 / 8.0);
                let d = central_cylindrical_to_direction(u, v, range);
                let uv = direction_to_central_cylindrical(unit(d), range);
                assert!((uv[0] - u).abs() < 1e-4 && (uv[1] - v).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn cylindrical_corners_hit_the_range_ends() {
        let range = [0.0, PI, -2.0, 2.0];
        assert!(near3(central_cylindrical_to_direction(0.0, 0.0, range), [1.0, 0.0, -2.0], 1e-6));
        assert!(near3(central_cylindrical_to_direction(1.0, 1.0, range), [-1.0, 0.0, 2.0], 1e-5));
    }

    #[test]
    fn equidistant_round_trips_inside_the_fov() {
        let fov = PI; // 180 degrees
        for i in 1..10 {
            for j in 1..10 {
                let (u, v) = (i as f32 / 10.0, j as f32 / 10.0);
                let d = fisheye_equidistant_to_direction(u, v, fov);
                if d == [0.0; 3] {
                    continue;
                }
                let uv = direction_to_fisheye_equidistant(d, fov);
                assert!((uv[0] - u).abs() < 1e-4 && (uv[1] - v).abs() < 1e-4, "{u} {v} -> {uv:?}");
            }
        }
    }

    #[test]
    fn equisolid_round_trips_inside_the_fov() {
        let (lens, fov, w, h) = (10.5, PI, 36.0, 24.0);
        for i in 1..10 {
            for j in 1..10 {
                let (u, v) = (i as f32 / 10.0, j as f32 / 10.0);
                let d = fisheye_equisolid_to_direction(u, v, lens, fov, w, h);
                if d == [0.0; 3] {
                    continue;
                }
                let uv = direction_to_fisheye_equisolid(d, lens, w, h);
                assert!((uv[0] - u).abs() < 1e-3 && (uv[1] - v).abs() < 1e-3, "{u} {v} -> {uv:?}");
            }
        }
    }

    #[test]
    fn fisheye_centre_looks_forward_and_outside_is_rejected() {
        assert!(near3(fisheye_equidistant_to_direction(0.5, 0.5, PI), [1.0, 0.0, 0.0], 1e-6));
        assert!(near3(fisheye_equisolid_to_direction(0.5, 0.5, 10.5, PI, 36.0, 24.0), [1.0, 0.0, 0.0], 1e-6));
        assert_eq!(fisheye_equidistant_to_direction(0.0, 0.0, PI), [0.0; 3]);
        assert_eq!(fisheye_equisolid_to_direction(0.0, 0.0, 10.5, PI, 36.0, 24.0), [0.0; 3]);
        // the edge of the circle is `fov / 2` from the axis
        let d = fisheye_equidistant_to_direction(1.0, 0.5, PI);
        assert!(d[0].abs() < 1e-5 && (d[1].abs() - 1.0).abs() < 1e-5);
    }
}
