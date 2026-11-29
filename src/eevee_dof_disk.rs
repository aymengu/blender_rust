//! EEVEE depth of field disk sample (source/blender/draw/engines/eevee/eevee_sampling.cc:
//! `Sampling::dof_disk_sample_get`): picks the sample on a web of rings, `ring * web_density` samples per ring.

use std::f64::consts::PI;

/// `(radius, theta)` of sample number `sample` (1 based like `sample_` after `step`). Zero rings give `(0, 0)`; a
/// non positive `web_density` or `sample_count` (never produced by Blender) also gives `(0, 0)` instead of dividing by zero.
pub fn dof_disk_sample_get(sample: i32, ring_count: i32, web_density: i32, sample_count: i32) -> (f32, f32) {
    if ring_count == 0 || web_density < 1 || sample_count < 1 {
        return (0.0, 0.0);
    }
    let mut s = sample - 1;
    let mut ring = 0;
    let mut ring_sample_count = 1;
    let mut ring_sample = 1;

    s *= web_density - 1;
    s %= sample_count;

    let mut samples_passed = 1;
    while s >= samples_passed {
        ring += 1;
        ring_sample_count = ring * web_density;
        ring_sample = s - samples_passed;
        ring_sample = (ring_sample + 1) % ring_sample_count;
        samples_passed += ring_sample_count;
    }
    (ring as f32 / ring_count as f32, (2.0 * PI * ring_sample as f64 / ring_sample_count as f64) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI as PI32;

    #[test]
    fn no_rings_gives_the_centre() {
        assert_eq!(dof_disk_sample_get(5, 0, 2, 7), (0.0, 0.0));
        assert_eq!(dof_disk_sample_get(5, 2, 0, 7), (0.0, 0.0));
    }

    #[test]
    fn samples_walk_the_rings() {
        let at = |s| dof_disk_sample_get(s, 2, 2, 7);
        let (r, t) = at(1);
        assert_eq!(r, 0.0);
        assert!((t - 2.0 * PI32).abs() < 1e-5);
        let (r, t) = at(2);
        assert_eq!(r, 0.5);
        assert!((t - PI32).abs() < 1e-5);
        assert_eq!(at(3), (0.5, 0.0));
        let (r, t) = at(4);
        assert_eq!(r, 1.0);
        assert!((t - PI32 / 2.0).abs() < 1e-5);
    }

    #[test]
    fn radius_stays_in_the_unit_range() {
        for s in 1..200 {
            let (r, t) = dof_disk_sample_get(s, 3, 4, 25);
            assert!((0.0..=1.0).contains(&r) && (0.0..=2.0 * PI32 + 1e-5).contains(&t));
        }
    }
}
