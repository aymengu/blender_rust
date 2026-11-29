//! Helpers of `source/blender/blenkernel/intern/particle_distribute.cc`. Pure functions, no GPU.

/// `distribute_binary_search`: the index in the cumulative `sum` array before `value` is crossed.
pub fn distribute_binary_search(sum: &[f32], value: f32) -> usize {
    let n = sum.len() as i64;
    let (mut low, mut high) = (0_i64, n - 1);
    if high == low {
        return low as usize;
    }
    if sum[low as usize] >= value {
        return low as usize;
    }
    if sum[(high - 1) as usize] < value {
        return high as usize;
    }
    while low < high {
        let mid = (low + high) / 2;
        if sum[mid as usize] >= value && sum[(mid - 1) as usize] < value {
            return mid as usize;
        }
        if sum[mid as usize] > value {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }
    low as usize
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// `mean_value_half_tan_v3` of two edge directions with their lengths.
fn mean_value_half_tan(d_curr: (V3, f32), d_next: (V3, f32)) -> f32 {
    let c = [
        d_curr.0[1] * d_next.0[2] - d_curr.0[2] * d_next.0[1],
        d_curr.0[2] * d_next.0[0] - d_curr.0[0] * d_next.0[2],
        d_curr.0[0] * d_next.0[1] - d_curr.0[1] * d_next.0[0],
    ];
    let area = len(c);
    if area != 0.0 {
        let result = (d_curr.1 * d_next.1 - dot(d_curr.0, d_next.0)) / area;
        if result.is_finite() {
            return result;
        }
    }
    0.0
}

/// `line_point_factor_v3`: position of `p` along the line `l1` -> `l2` (0 for a degenerate line).
fn line_point_factor(p: V3, l1: V3, l2: V3) -> f32 {
    let u = sub(l2, l1);
    let d = dot(u, u);
    if d == 0.0 { 0.0 } else { dot(sub(p, l1), u) / d }
}

/// `interp_weights_poly_v3`: mean value weights of `co` in the polygon `v` (3 or more vertices) written to `w`.
pub fn interp_weights_poly_v3(w: &mut [f32], v: &[V3], co: V3) {
    let n = v.len();
    let mut max_value = 0.0_f32;
    for p in v {
        for k in 0..3 {
            max_value = max_value.max((p[k] - co[k]).abs());
        }
    }
    let eps = 16.0 * f32::EPSILON * max_value;
    let eps_sq = eps * eps;
    let dir = |a: V3| {
        let d = sub(a, co);
        (d, len(d))
    };
    let mut i_curr = n - 1;
    let mut i_next = 0;
    let mut d_next = dir(v[n - 1]);
    let mut ht_prev = mean_value_half_tan(dir(v[n - 2]), d_next);
    let mut total = 0.0_f32;
    let (mut is_point, mut is_segment) = (false, false);
    while i_next < n {
        if d_next.1 < eps {
            is_point = true;
            break;
        }
        if crate::sculpt_curves_delete::dist_sq_to_segment_v3(co, v[i_curr], v[i_next]) < eps_sq {
            is_segment = true;
            break;
        }
        let d_curr = d_next;
        d_next = dir(v[i_next]);
        let ht = mean_value_half_tan(d_curr, d_next);
        w[i_curr] = (ht_prev + ht) / d_curr.1;
        total += w[i_curr];
        i_curr = i_next;
        i_next += 1;
        ht_prev = ht;
        if i_next == n {
            break;
        }
    }
    if is_point || is_segment {
        w[..n].fill(0.0);
        if is_point {
            w[i_curr] = 1.0;
        } else {
            let fac = line_point_factor(co, v[i_curr], v[i_next]).clamp(0.0, 1.0);
            w[i_curr] = 1.0 - fac;
            w[i_next] = fac;
        }
    } else if total != 0.0 {
        for x in &mut w[..n] {
            *x /= total;
        }
    }
}

/// `psys_uv_to_w`: interpolation weights of a face uv; a triangle folds the uv square onto its half.
pub fn psys_uv_to_w(mut u: f32, mut v: f32, quad: bool) -> [f32; 4] {
    if !quad {
        if u + v > 1.0 {
            v = 1.0 - v;
        } else {
            u = 1.0 - u;
        }
    }
    let co = [u, v, 0.0];
    let mut w = [0.0_f32; 4];
    if quad {
        interp_weights_poly_v3(&mut w, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], co);
    } else {
        interp_weights_poly_v3(&mut w[..3], &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]], co);
        w[3] = 0.0;
    }
    w
}

/// `hammersley_create`: `n` points `(k / n + ofs0, radical_inverse(k) + ofs1)` modulo 1 with offsets drawn from the
/// seeded generator; written as `out[2k]`, `out[2k + 1]`.
pub fn hammersley_create(out: &mut [f32], n: i32, seed: i32, amount: f32) {
    let mut rng = crate::bli_rand::Rng::new(31415926_i32.wrapping_add(n).wrapping_add(seed) as u32);
    let ofs0 = rng.get_double() + amount as f64;
    let ofs1 = rng.get_double() + amount as f64;
    for k in 0..n.max(0) as usize {
        let t = crate::bli_rand::hammersley_1d(k as u32);
        out[2 * k] = ((k as f64 / n as f64 + ofs0) % 1.0) as f32;
        out[2 * k + 1] = ((t + ofs1) % 1.0) as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// First index whose cumulative value reaches `value`, clamped to the last entry.
    fn linear(sum: &[f32], value: f32) -> usize {
        sum.iter().position(|&s| s >= value).unwrap_or(sum.len() - 1)
    }

    #[test]
    fn single_element_returns_zero() {
        assert_eq!(distribute_binary_search(&[1.0], 0.5), 0);
        assert_eq!(distribute_binary_search(&[1.0], 5.0), 0);
    }

    #[test]
    fn value_below_first_and_above_last() {
        let sum = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(distribute_binary_search(&sum, 0.2), 0);
        assert_eq!(distribute_binary_search(&sum, 9.0), 3);
    }

    #[test]
    fn exact_hit_and_in_between() {
        let sum = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(distribute_binary_search(&sum, 3.0), 2);
        assert_eq!(distribute_binary_search(&sum, 3.5), 3);
        assert_eq!(distribute_binary_search(&sum, 1.0), 0);
    }

    #[test]
    fn matches_a_linear_scan_over_ramps() {
        for n in 2..100 {
            let sum: Vec<f32> = (1..=n).map(|i| i as f32).collect();
            for k in 0..=(4 * n) {
                let v = k as f32 / 4.0;
                assert_eq!(distribute_binary_search(&sum, v), linear(&sum, v), "n={n} v={v}");
            }
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn quad_corners_give_unit_weights() {
        for (i, (u, v)) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().enumerate() {
            let w = psys_uv_to_w(u, v, true);
            for k in 0..4 {
                assert!(near(w[k], if k == i { 1.0 } else { 0.0 }), "corner {i} w={w:?}");
            }
        }
    }

    #[test]
    fn quad_centre_is_uniform_and_weights_sum_to_one() {
        let w = psys_uv_to_w(0.5, 0.5, true);
        assert!(w.iter().all(|&x| near(x, 0.25)), "{w:?}");
        for i in 0..=10 {
            for j in 0..=10 {
                let w = psys_uv_to_w(i as f32 / 10.0, j as f32 / 10.0, true);
                assert!(near(w.iter().sum::<f32>(), 1.0));
            }
        }
    }

    #[test]
    fn triangle_fold_keeps_weights_valid() {
        for i in 0..=10 {
            for j in 0..=10 {
                let w = psys_uv_to_w(i as f32 / 10.0, j as f32 / 10.0, false);
                assert_eq!(w[3], 0.0);
                assert!(near(w.iter().sum::<f32>(), 1.0), "{w:?}");
                assert!(w.iter().all(|&x| (-1e-5..=1.0 + 1e-5).contains(&x)), "{w:?}");
            }
        }
        // (0.5, 0.5) folds onto the diagonal edge between vertices 0 and 2
        let w = psys_uv_to_w(0.5, 0.5, false);
        assert!(near(w[0], 0.5) && near(w[1], 0.0) && near(w[2], 0.5), "{w:?}");
    }

    #[test]
    fn poly_weights_reproduce_the_point() {
        let v = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let co = [0.7, 0.3, 0.0];
        let mut w = [0.0; 4];
        interp_weights_poly_v3(&mut w, &v, co);
        let x: f32 = (0..4).map(|i| w[i] * v[i][0]).sum();
        let y: f32 = (0..4).map(|i| w[i] * v[i][1]).sum();
        assert!(near(x, 0.7) && near(y, 0.3), "{w:?}");
    }

    #[test]
    fn hammersley_points_follow_the_formula() {
        let n = 16;
        let mut out = vec![0.0_f32; 2 * n as usize];
        hammersley_create(&mut out, n, 3, 0.0);
        let mut rng = crate::bli_rand::Rng::new((31415926 + n + 3) as u32);
        let (o0, o1) = (rng.get_double(), rng.get_double());
        for k in 0..n as usize {
            let x = ((k as f64 / n as f64 + o0) % 1.0) as f32;
            let y = ((crate::bli_rand::hammersley_1d(k as u32) + o1) % 1.0) as f32;
            assert_eq!((out[2 * k], out[2 * k + 1]), (x, y));
            assert!((0.0..1.0).contains(&out[2 * k]) && (0.0..1.0).contains(&out[2 * k + 1]));
        }
    }

    #[test]
    fn hammersley_is_deterministic_and_seed_dependent() {
        let (mut a, mut b, mut c) = (vec![0.0; 20], vec![0.0; 20], vec![0.0; 20]);
        hammersley_create(&mut a, 10, 1, 0.25);
        hammersley_create(&mut b, 10, 1, 0.25);
        hammersley_create(&mut c, 10, 2, 0.25);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
