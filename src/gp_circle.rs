//! Port of `generate_circle_from_point` (grease_pencil_geom.cc): full circle around a point.
#![allow(dead_code)]

/// Appends 2^(n+2) perimeter points (n = `corner_subdivisions`) starting at `pt + (radius,0,0)`,
/// counter-clockwise in the XY plane, plus the matching source point indices.
pub fn generate_circle_from_point(
    pt: [f32; 3],
    radius: f32,
    corner_subdivisions: u32,
    src_point_index: i32,
    r_perimeter: &mut Vec<[f32; 3]>,
    r_src_indices: &mut Vec<i32>,
) {
    let num_points = 1usize << (corner_subdivisions + 2);
    let delta_angle = 2.0 * std::f32::consts::PI / num_points as f32;
    let (delta_sin, delta_cos) = delta_angle.sin_cos();
    let mut vec = [radius, 0.0f32, 0.0];
    for _ in 0..num_points {
        r_perimeter.push([pt[0] + vec[0], pt[1] + vec[1], pt[2] + vec[2]]);
        r_src_indices.push(src_point_index);
        let x = delta_cos * vec[0] - delta_sin * vec[1];
        let y = delta_sin * vec[0] + delta_cos * vec[1];
        vec = [x, y, 0.0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen(n: u32) -> (Vec<[f32; 3]>, Vec<i32>) {
        let (mut p, mut s) = (vec![], vec![]);
        generate_circle_from_point([1.0, 2.0, 3.0], 2.0, n, 7, &mut p, &mut s);
        (p, s)
    }

    #[test]
    fn point_count_is_two_pow_n_plus_two() {
        for n in 0..5 {
            let (p, s) = gen(n);
            assert_eq!(p.len(), 1 << (n + 2));
            assert!(s.iter().all(|&i| i == 7) && s.len() == p.len());
        }
    }

    #[test]
    fn points_lie_on_circle_starting_at_plus_x() {
        let (p, _) = gen(3);
        assert_eq!(p[0], [3.0, 2.0, 3.0]);
        for q in &p {
            let d = ((q[0] - 1.0).powi(2) + (q[1] - 2.0).powi(2)).sqrt();
            assert!((d - 2.0).abs() < 1e-4);
            assert_eq!(q[2], 3.0);
        }
        // counter-clockwise quarter turn after num_points / 4 steps
        assert!((p[8][0] - 1.0).abs() < 1e-4 && (p[8][1] - 4.0).abs() < 1e-4);
    }

    #[test]
    fn appends_without_clearing() {
        let (mut p, mut s) = gen(0);
        generate_circle_from_point([0.0; 3], 1.0, 0, 1, &mut p, &mut s);
        assert_eq!((p.len(), s.len()), (8, 8));
    }
}
