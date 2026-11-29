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
}
