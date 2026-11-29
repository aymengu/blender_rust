//! Port of `ramer_douglas_peucker_simplify` (grease_pencil_geom.cc).
#![allow(dead_code)]

use std::ops::Range;

/// Marks points inside `range` to delete. `dist(first, last, index)` is the distance of
/// `index` from the line (first, last). Returns the number of points to remove.
pub fn ramer_douglas_peucker_simplify(
    range: Range<usize>,
    epsilon: f32,
    dist: impl Fn(usize, usize, usize) -> f32,
    points_to_delete: &mut [bool],
) -> usize {
    points_to_delete[range.clone()].fill(false);
    let mut total = 0;
    let mut stack = vec![range];
    while let Some(sub) = stack.pop() {
        let len = sub.end - sub.start;
        if len < 3 {
            continue;
        }
        let first = sub.start;
        let last = sub.end - 1;
        let mut max_dist = -1.0f32;
        let mut max_index = 0usize;
        for index in first + 1..last {
            let d = dist(first, last, index);
            if d > max_dist {
                max_dist = d;
                max_index = index - first;
            }
        }
        if max_dist > epsilon {
            stack.push(first..first + max_index + 1);
            stack.push(first + max_index..sub.end);
        } else {
            total += len - 2;
            points_to_delete[first + 1..last].fill(true);
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_dist(p: &[[f32; 2]]) -> impl Fn(usize, usize, usize) -> f32 + '_ {
        move |a, b, i| {
            let (a, b, c) = (p[a], p[b], p[i]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if l == 0.0 {
                return ((c[0] - a[0]).powi(2) + (c[1] - a[1]).powi(2)).sqrt();
            }
            ((c[0] - a[0]) * d[1] - (c[1] - a[1]) * d[0]).abs() / l
        }
    }

    #[test]
    fn collinear_collapse() {
        let p: Vec<[f32; 2]> = (0..6).map(|i| [i as f32, 0.0]).collect();
        let mut del = vec![false; 6];
        let n = ramer_douglas_peucker_simplify(0..6, 0.1, line_dist(&p), &mut del);
        assert_eq!(n, 4);
        assert_eq!(del, [false, true, true, true, true, false]);
    }

    #[test]
    fn epsilon_zero_keeps_corner() {
        let p = [[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]];
        let mut del = vec![true; 3];
        let n = ramer_douglas_peucker_simplify(0..3, 0.0, line_dist(&p), &mut del);
        assert_eq!(n, 0);
        assert_eq!(del, [false; 3]);
    }

    #[test]
    fn short_ranges_kept_and_subrange() {
        let p = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]];
        let mut del = vec![false; 4];
        assert_eq!(ramer_douglas_peucker_simplify(0..2, 1.0, line_dist(&p), &mut del), 0);
        assert_eq!(ramer_douglas_peucker_simplify(1..4, 0.1, line_dist(&p), &mut del), 1);
        assert_eq!(del, [false, false, true, false]);
    }
}
