//! EEVEE sampling CDF helpers (`eevee_sampling.cc`: `Sampling::cdf_from_curvemapping`, `Sampling::cdf_invert`).

/// Fills `cdf` (len > 1) from a curve evaluated on (0, 1]; normalized so the last entry is exactly 1.
pub fn cdf_from_curve(curve: impl Fn(f32) -> f32, cdf: &mut [f32]) {
    assert!(cdf.len() > 1);
    let n = cdf.len() - 1;
    cdf[0] = 0.0;
    for u in 0..n {
        cdf[u + 1] = cdf[u] + curve((u + 1) as f32 / n as f32);
    }
    let last = cdf[n];
    for v in cdf.iter_mut() {
        *v /= last;
    }
    cdf[n] = 1.0;
}

/// Inverts a CDF (first 0, last 1) into `inverted` samples. Blender rescans per sample (O(n*m)); the targets are
/// increasing, so one forward cursor gives the same result in O(n+m).
pub fn cdf_invert(cdf: &[f32], inverted: &mut [f32]) {
    assert!(cdf.first() == Some(&0.0) && cdf.last() == Some(&1.0));
    let m = inverted.len();
    let mut i = 1;
    for (u, out) in inverted.iter_mut().enumerate() {
        let x = (u as f32 / (m as f32 - 1.0)).clamp(1e-5, 1.0 - 1e-5);
        while i < cdf.len() && cdf[i] < x {
            i += 1;
        }
        if i < cdf.len() {
            let t = (x - cdf[i]) / (cdf[i] - cdf[i - 1]);
            *out = (i as f32 + t) / (cdf.len() - 1) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_curve_gives_linear_cdf_ending_at_one() {
        let mut cdf = [0.0; 5];
        cdf_from_curve(|_| 0.7, &mut cdf);
        assert_eq!(cdf[4], 1.0);
        for (i, v) in cdf.iter().enumerate() {
            assert!((v - i as f32 / 4.0).abs() < 1e-6);
        }
    }

    #[test]
    fn inverting_linear_cdf_is_identity() {
        let cdf: Vec<f32> = (0..9).map(|i| i as f32 / 8.0).collect();
        let mut inv = [0.0; 9];
        cdf_invert(&cdf, &mut inv);
        for (u, v) in inv.iter().enumerate() {
            assert!((v - u as f32 / 8.0).abs() < 1e-4, "{u}: {v}");
        }
    }

    #[test]
    fn inverse_is_monotonic_and_matches_naive_scan() {
        let mut cdf = [0.0; 17];
        cdf_from_curve(|x| 0.1 + x * x, &mut cdf);
        let mut inv = [0.0; 33];
        cdf_invert(&cdf, &mut inv);
        assert!(inv.windows(2).all(|w| w[0] <= w[1]));
        for (u, v) in inv.iter().enumerate() {
            let x = (u as f32 / 32.0).clamp(1e-5, 1.0 - 1e-5);
            let i = (1..cdf.len()).find(|&i| cdf[i] >= x).unwrap();
            let want = (i as f32 + (x - cdf[i]) / (cdf[i] - cdf[i - 1])) / 16.0;
            assert_eq!(*v, want);
        }
    }
}
