//! Port of `polyline_detect_corners` (grease_pencil_geom.cc) and
//! `curve_fit_corners_detect_db` (extern/curve_fit_nd/intern/curve_fit_corners_detect.c), 2D only.
#![allow(dead_code)]

type V2 = [f64; 2];

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len_sq(a: V2, b: V2) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}
fn normalized(a: V2, b: V2) -> V2 {
    let d = sub(a, b);
    let l = dot(d, d).sqrt();
    if l == 0.0 { [0.0; 2] } else { [d[0] / l, d[1] / l] }
}

fn cos_vnvnvn(v0: V2, v1: V2, v2: V2) -> f64 {
    let d0 = normalized(v0, v1);
    let d1 = normalized(v1, v2);
    dot(d0, d1).clamp(-1.0, 1.0)
}

fn isect_line_sphere(l1: V2, l2: V2, sp: V2, r: f64) -> Option<V2> {
    let ldir = sub(l2, l1);
    let tvec = sub(l1, sp);
    let a = dot(ldir, ldir);
    let b = 2.0 * dot(ldir, tvec);
    let c = dot(sp, sp) + dot(l1, l1) - 2.0 * dot(sp, l1) - r * r;
    let i = b * b - 4.0 * a * c;
    if i < 0.0 || a == 0.0 {
        return None;
    }
    let mu = if i == 0.0 { -b / (2.0 * a) } else { (-b + i.sqrt()) / (2.0 * a) };
    Some([ldir[0] * mu + l1[0], ldir[1] * mu + l1[1]])
}

fn point_corner_measure(
    points: &[V2],
    i: i64,
    i_prev_init: i64,
    i_next_init: i64,
    radius: f64,
    samples_max: u32,
) -> Option<(V2, V2)> {
    let n = points.len() as i64;
    let p = points[i as usize];
    let radius_sq = radius * radius;
    let mut i_prev = i_prev_init;
    let i_prev_next = i_prev + 1;
    let mut sample = 0u32;
    loop {
        let over = sample > samples_max;
        sample += 1;
        if i_prev == -1 || over {
            return None;
        }
        if len_sq(p, points[i_prev as usize]) < radius_sq {
            i_prev -= 1;
        } else {
            break;
        }
    }
    let mut i_next = i_next_init;
    let i_next_prev = i_next - 1;
    sample = 0;
    loop {
        let over = sample > samples_max;
        sample += 1;
        if i_next == n || over {
            return None;
        }
        if len_sq(p, points[i_next as usize]) < radius_sq {
            i_next += 1;
        } else {
            break;
        }
    }
    let r_prev = isect_line_sphere(points[i_prev as usize], points[i_prev_next as usize], p, radius)?;
    let r_next = isect_line_sphere(points[i_next as usize], points[i_next_prev as usize], p, radius)?;
    Some((r_prev, r_next))
}

fn point_corner_angle(
    points: &[V2],
    i: usize,
    radius_mid: f64,
    radius_max: f64,
    angle_threshold: f64,
    angle_threshold_cos: f64,
    samples_max: u32,
) -> f64 {
    if i == 0 || i == points.len() - 1 {
        return 0.0;
    }
    let p = points[i];
    if cos_vnvnvn(points[i - 1], p, points[i + 1]) > angle_threshold_cos {
        return 0.0;
    }
    let ii = i as i64;
    if let Some((mp, mn)) = point_corner_measure(points, ii, ii - 1, ii + 1, radius_mid, samples_max) {
        let angle_mid_cos = cos_vnvnvn(mp, p, mn);
        if angle_mid_cos < angle_threshold_cos {
            if let Some((xp, xn)) =
                point_corner_measure(points, ii, ii - 1, ii + 1, radius_max, samples_max)
            {
                let angle_mid = angle_mid_cos.acos();
                let angle_max = cos_vnvnvn(xp, p, xn).acos() / 2.0;
                let diff = angle_mid - angle_max;
                if diff > angle_threshold {
                    return diff;
                }
            }
        }
    }
    0.0
}

/// Indices of detected corners (always includes first and last point), or empty when none.
pub fn polyline_detect_corners(
    points: &[[f32; 2]],
    radius_min: f32,
    radius_max: f32,
    samples_max: u32,
    angle_threshold: f32,
) -> Vec<usize> {
    if points.is_empty() {
        return vec![];
    }
    if points.len() == 1 {
        return vec![0];
    }
    let pts: Vec<V2> = points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let (radius_min, radius_max, angle_threshold) =
        (radius_min as f64, radius_max as f64, angle_threshold as f64);
    let cos_t = angle_threshold.cos();
    let radius_mid = (radius_min + radius_max) / 2.0;
    let n = pts.len();
    let mut angles: Vec<f64> = (0..n)
        .map(|i| point_corner_angle(&pts, i, radius_mid, radius_max, angle_threshold, cos_t, samples_max))
        .collect();
    if angles.iter().all(|&a| a == 0.0) {
        return vec![];
    }
    let radius_min_sq = radius_min * radius_min;
    let mut start = 0;
    while start < n {
        let mut end = start;
        if angles[start] != 0.0 {
            let mut next = start + 1;
            let mut best = start;
            while next < n {
                if angles[next] == 0.0 || len_sq(pts[next - 1], pts[next]) > radius_min_sq {
                    break;
                }
                if angles[best] < angles[next] {
                    best = next;
                }
                end = next;
                next += 1;
            }
            if start != end {
                for i in start..=end {
                    if i != best {
                        angles[i] = 0.0;
                    }
                }
            }
        }
        start = end + 1;
    }
    let mut out = vec![0];
    out.extend((0..n).filter(|&i| angles[i] != 0.0));
    out.push(n - 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lshape() -> Vec<[f32; 2]> {
        let mut p: Vec<[f32; 2]> = (0..=10).map(|i| [i as f32, 0.0]).collect();
        p.extend((1..=10).map(|i| [10.0, i as f32]));
        p
    }

    #[test]
    fn right_angle_detected() {
        let c = polyline_detect_corners(&lshape(), 1.0, 3.0, 32, 0.5);
        assert_eq!(c, vec![0, 10, 20]);
    }

    #[test]
    fn straight_line_has_none() {
        let p: Vec<[f32; 2]> = (0..20).map(|i| [i as f32, 0.0]).collect();
        assert!(polyline_detect_corners(&p, 1.0, 3.0, 32, 1.0).is_empty());
    }

    #[test]
    fn threshold_respected_and_trivial_inputs() {
        assert!(polyline_detect_corners(&lshape(), 1.0, 3.0, 32, 1.2).is_empty());
        assert!(polyline_detect_corners(&[], 1.0, 3.0, 32, 1.0).is_empty());
        assert_eq!(polyline_detect_corners(&[[0.0, 0.0]], 1.0, 3.0, 32, 1.0), vec![0]);
    }
}
