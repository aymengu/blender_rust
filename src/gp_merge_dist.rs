//! Port of `curve_merge_by_distance` (grease_pencil_geom.cc) and the 1D case of
//! `kdtree::calc_duplicates` (blenlib/intern/kdtree.cc).
#![allow(dead_code)]

/// `kdtree::calc_duplicates` for 1D points, visiting `0..points.len()` in order. Radius is
/// inclusive (compared on squared distance). Returns the number of points merged.
pub fn calc_duplicates_1d(points: &[f32], range: f32, duplicates: &mut [i32]) -> i32 {
    if range < 0.0 {
        return 0;
    }
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|&a, &b| points[a].total_cmp(&points[b]));
    let r_sq = range * range;
    let mut found = 0;
    for index in 0..points.len() {
        if duplicates[index] != -1 && duplicates[index] != index as i32 {
            continue;
        }
        let p = points[index];
        let before = found;
        // Window wide enough to cover the radius; exact test below uses squared distance.
        let lo = order.partition_point(|&o| points[o] < p - range - range.abs() * 1e-5 - 1e-30);
        for &other in &order[lo..] {
            let d = points[other] - p;
            if d > range + range.abs() * 1e-5 + 1e-30 {
                break;
            }
            if d * d <= r_sq && other != index && duplicates[other] == -1 {
                duplicates[other] = index as i32;
                found += 1;
            }
        }
        if found != before {
            duplicates[index] = index as i32;
        }
    }
    found
}

/// `curve_merge_by_distance`. `selection` are absolute point indices (ascending) inside the
/// curve starting at `points_first`; `distances` and `r_merge_indices` are curve-relative.
pub fn curve_merge_by_distance(
    points_first: usize,
    distances: &[f32],
    selection: &[usize],
    merge_distance: f32,
    r_merge_indices: &mut [i32],
) -> i32 {
    let selected: Vec<f32> = selection.iter().map(|&i| distances[i - points_first]).collect();
    let mut sel_merge = vec![-1i32; selection.len()];
    let count = calc_duplicates_1d(&selected, merge_distance, &mut sel_merge);
    for (i, v) in r_merge_indices.iter_mut().enumerate() {
        *v = i as i32;
    }
    for (pos, &src) in selection.iter().enumerate() {
        let m = sel_merge[pos];
        if m != -1 {
            r_merge_indices[src - points_first] = (selection[m as usize] - points_first) as i32;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_points_merge_into_cluster_start() {
        let d = [0.0, 0.1, 0.2, 5.0, 5.05];
        let sel: Vec<usize> = (0..5).collect();
        let mut r = [0; 5];
        let n = curve_merge_by_distance(0, &d, &sel, 0.25, &mut r);
        assert_eq!(n, 3);
        assert_eq!(r, [0, 0, 0, 3, 3]);
    }

    #[test]
    fn far_points_kept_identity() {
        let d = [0.0, 1.0, 2.0, 3.0];
        let sel: Vec<usize> = (0..4).collect();
        let mut r = [9; 4];
        assert_eq!(curve_merge_by_distance(0, &d, &sel, 0.5, &mut r), 0);
        assert_eq!(r, [0, 1, 2, 3]);
    }

    #[test]
    fn order_preserved_with_offset_and_partial_selection() {
        // Curve starts at point 10; point 12 is unselected so it is never merged.
        let d = [0.0, 0.05, 0.06, 0.07];
        let sel = [10usize, 11, 13];
        let mut r = [0; 4];
        let n = curve_merge_by_distance(10, &d, &sel, 0.1, &mut r);
        assert_eq!(n, 2);
        assert_eq!(r, [0, 0, 2, 0]);
    }

    #[test]
    fn inclusive_radius_and_no_chains() {
        let d = [0.0, 0.5, 1.0];
        let sel = [0usize, 1, 2];
        let mut r = [0; 3];
        curve_merge_by_distance(0, &d, &sel, 0.5, &mut r);
        // 0 claims 1 (inclusive); 2 is then claimed by nobody, since 1 is already merged.
        assert_eq!(r, [0, 0, 2]);
    }
}
