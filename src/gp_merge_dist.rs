//! Port of `curve_merge_by_distance` (grease_pencil_geom.cc) with the 1D
//! `kdtree::calc_duplicates` (blenlib/intern/kdtree.cc) it relies on.
#![allow(dead_code)]

/// `calc_duplicates` over 1D `values`, visiting points in index order. Radius is inclusive.
/// `duplicates[i]` is -1, the target index it merged into, or its own index when it is a target.
fn calc_duplicates_1d(values: &[f32], range: f32, duplicates: &mut [i32]) -> usize {
    if range < 0.0 {
        return 0;
    }
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let sorted: Vec<f32> = order.iter().map(|&i| values[i]).collect();
    let r_sq = range * range;
    let mut found = 0;
    for index in 0..values.len() {
        let d = duplicates[index];
        if d != -1 && d != index as i32 {
            continue;
        }
        let before = found;
        let p = values[index];
        let lo = sorted.partition_point(|&v| v < p - range);
        for k in lo..sorted.len() {
            if sorted[k] > p + range {
                break;
            }
            let other = order[k];
            let dist = sorted[k] - p;
            if dist * dist > r_sq {
                continue;
            }
            if other != index && duplicates[other] == -1 {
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

/// `distances`: per point of the curve (curve-local). `selection`: ascending curve-local
/// point indices. Fills `r_merge_indices` (identity, then merged points -> target) and returns
/// the number of merged points.
pub fn curve_merge_by_distance(
    distances: &[f32],
    selection: &[usize],
    merge_distance: f32,
    r_merge_indices: &mut [i32],
) -> usize {
    let selected: Vec<f32> = selection.iter().map(|&i| distances[i]).collect();
    let mut sel_merge = vec![-1i32; selection.len()];
    let count = calc_duplicates_1d(&selected, merge_distance, &mut sel_merge);
    for (i, v) in r_merge_indices.iter_mut().enumerate() {
        *v = i as i32;
    }
    for (pos, &src) in selection.iter().enumerate() {
        let m = sel_merge[pos];
        if m != -1 {
            r_merge_indices[src] = selection[m as usize] as i32;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_points_merge_into_cluster_start() {
        let d = [0.0, 0.1, 0.2, 1.0, 1.05];
        let sel: Vec<usize> = (0..5).collect();
        let mut m = [0; 5];
        let n = curve_merge_by_distance(&d, &sel, 0.25, &mut m);
        assert_eq!(n, 3);
        assert_eq!(m, [0, 0, 0, 3, 3]);
    }

    #[test]
    fn far_points_kept_and_inclusive_radius() {
        let d = [0.0, 1.0, 2.0];
        let sel = [0, 1, 2];
        let mut m = [0; 3];
        assert_eq!(curve_merge_by_distance(&d, &sel, 0.5, &mut m), 0);
        assert_eq!(m, [0, 1, 2]);
        assert_eq!(curve_merge_by_distance(&d, &sel, 1.0, &mut m), 2);
        assert_eq!(m, [0, 0, 2]);
    }

    #[test]
    fn selection_subset_only_merges_selected() {
        let d = [0.0, 0.1, 0.2, 0.3];
        let mut m = [0; 4];
        let n = curve_merge_by_distance(&d, &[1, 2, 3], 0.15, &mut m);
        assert_eq!(n, 1);
        assert_eq!(m, [0, 1, 1, 3]);
    }
}
