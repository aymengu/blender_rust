//! Screen-space level-of-detail control: quad-budget feedback, per-tile error, level hysteresis, pop score and the
//! raster cost model.
//!
//! Migrated from Infinimesh `src/main.rs` (part A of the LOD logic; the SAGE level allocator follows in a later step).
//! Formulas and constants are unchanged.

use super::patch::*;

/// Quad-budget feedback: coarsen fast when far over budget, slowly when slightly over, refine slowly when well under.
fn next_lod_scale(scale: f32, drawn_quads: f64) -> f32 {
    let f = if drawn_quads > QUAD_BUDGET * 2.0 {
        1.3
    } else if drawn_quads > QUAD_BUDGET {
        1.06
    } else if drawn_quads < QUAD_BUDGET * 0.6 {
        0.92
    } else {
        1.0
    };
    (scale * f).clamp(1.0, 4096.0)
}

/// Screen-space geometric error (px) of a tile drawn at `level` (2^level segments per edge of `edge_px` px) against the
/// finest level `lmax`, which is the reference surface. Chord sagitta model: segment = edge_px / 2^level, error = curv * segment^2 / 8
/// with `curv` the curvature in 1/px (0 = flat). Quadratic, so it drops by 4 per level step; exactly 0 at `level >= lmax`.
/// Pure model for the joint error/stability/cost budget; not wired.
#[allow(dead_code)]
fn tile_error_px(edge_px: f32, level: u32, lmax: u32, curv: f32) -> f32 {
    if level >= lmax || !(edge_px > 0.0) || !(curv > 0.0) {
        return 0.0;
    }
    let seg = edge_px / (2.0f32).powi(level.min(30) as i32);
    curv * seg * seg * 0.125
}

/// Per-edge level with hysteresis. `want` = log2(max(edge_px / target_px, 1)) as in `lv_of` (before the ceil), `prev` = level used
/// for this edge last frame, `band` in levels (>= 0). Plain `lv_of` gives ceil(want); `prev` is kept while it is still within `band`
/// of that choice: prev - 1 - band < want <= prev + band. band 0 equals `lv_of`. Pure in (prev, want, band, cap): two patches sharing
/// an edge get the same level only if they also share `prev`, so a real wiring must store `prev` per edge, never per tile (invariant 3).
/// Not wired.
#[allow(dead_code)]
fn level_with_hysteresis(prev: u32, want: f32, band: f32, cap: u32) -> u32 {
    let w = if want.is_nan() { 0.0 } else { want.max(0.0) };
    let band = if band.is_nan() { 0.0 } else { band.max(0.0) };
    let plain = (w.ceil() as u32).min(cap);
    let p = prev.min(cap);
    let pf = p as f32;
    if w > pf - 1.0 - band && w <= pf + band {
        p
    } else {
        plain
    }
}

/// Popping score between two frames: sum over tiles of `areas_px[i] * |cur[i] - prev[i]|` (screen area in px^2 times the level
/// change), so one level step over a tile scores exactly its area. The three slices are the same tiles in the same order;
/// extra entries in the longer slices are ignored, non-finite or negative areas count as 0. 0 means no visible level change.
/// Pure metric for the HUD and tests; not wired.
#[allow(dead_code)]
fn pop_score(prev_levels: &[u32], cur_levels: &[u32], areas_px: &[f32]) -> f32 {
    let n = prev_levels.len().min(cur_levels.len()).min(areas_px.len());
    let mut sum = 0.0f64;
    for i in 0..n {
        let a = areas_px[i];
        if a.is_finite() && a > 0.0 {
            let d = (cur_levels[i] as i64 - prev_levels[i] as i64).unsigned_abs();
            sum += a as f64 * d as f64;
        }
    }
    sum as f32
}

/// Relative cost model (arbitrary units, only ratios matter) for hardware raster vs a compute visibility-buffer rasteriser.
/// Hardware: per quad `hw_setup` + `hw_px` * shaded pixels, where tiny triangles shade whole 2x2 helper blocks, modelled as
/// a + 2*sqrt(a) + 1 for an area of `a` px^2. Compute: per quad `cs_setup` + `cs_px` * a, plus `cs_fixed` per frame (clear, resolve).
/// Constants are a first estimate to be calibrated with HUD timings (docs/DECISIONS.md); not wired.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct RasterCostModel {
    hw_setup: f64,
    hw_px: f64,
    cs_setup: f64,
    cs_px: f64,
    cs_fixed: f64,
}

#[allow(dead_code)]
impl RasterCostModel {
    const DEFAULT: RasterCostModel = RasterCostModel { hw_setup: 1.0, hw_px: 0.5, cs_setup: 1.2, cs_px: 1.0, cs_fixed: 2.0e4 };

    /// (hardware cost, compute cost) of `quads` quads of average area `avg_quad_px` (px^2). Bad inputs cost 0.
    fn costs(&self, avg_quad_px: f32, quads: f64) -> (f64, f64) {
        if !(avg_quad_px > 0.0) || !avg_quad_px.is_finite() || !(quads > 0.0) || !quads.is_finite() {
            return (0.0, 0.0);
        }
        let a = avg_quad_px as f64;
        let hw = quads * (self.hw_setup + self.hw_px * (a + 2.0 * a.sqrt() + 1.0));
        let cs = quads * (self.cs_setup + self.cs_px * a) + self.cs_fixed;
        (hw, cs)
    }
}

/// True when the compute rasteriser is estimated cheaper than hardware raster for this frame's quads.
#[allow(dead_code)]
fn micro_raster_wins(avg_quad_px: f32, quads: f64, m: &RasterCostModel) -> bool {
    let (hw, cs) = m.costs(avg_quad_px, quads);
    cs < hw
}

/// GPU cull+draw time (ms) the v2 controller steers to when timestamps are available (half of a 60 Hz frame).
const GPU_MS_BUDGET: f32 = 8.0;

/// Parameters of `next_lod_scale_v2`. `gpu_ms_budget` 0 turns the GPU-time term off.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct BudgetParams {
    quad_budget: f64,
    gpu_ms_budget: f32,
    /// Largest scale factor per frame when coarsening (> 1) and smallest when refining (< 1): the frame-to-frame rate limit.
    max_coarsen: f32,
    max_refine: f32,
    /// Load ratios in [1 - deadband, 1] leave the scale unchanged.
    deadband: f32,
}

#[allow(dead_code)]
impl BudgetParams {
    const DEFAULT: BudgetParams = BudgetParams { quad_budget: QUAD_BUDGET, gpu_ms_budget: 0.0, max_coarsen: 1.5, max_refine: 0.92, deadband: 0.2 };
}

/// Budget controller v2. Drawn quads fall as 1/scale^2, so the exact correction for a load ratio r = max(quads / budget,
/// gpu_ms / gpu_budget) is sqrt(r / centre), centre = the middle of the deadband. The factor is rate limited per frame
/// (temporal stability) and the result clamped like `next_lod_scale`. Non-finite inputs keep the scale. Wired behind the "Budget controller v2" toggle (key K, default off); gpu_ms is not fed yet (0).
#[allow(dead_code)]
fn next_lod_scale_v2(scale: f32, drawn_quads: f64, gpu_ms: f32, p: &BudgetParams) -> f32 {
    if !scale.is_finite() || !drawn_quads.is_finite() || !(p.quad_budget > 0.0) {
        return scale;
    }
    let mut r = (drawn_quads / p.quad_budget).max(0.0);
    if p.gpu_ms_budget > 0.0 && gpu_ms.is_finite() && gpu_ms > 0.0 {
        r = r.max((gpu_ms / p.gpu_ms_budget) as f64);
    }
    let dead = p.deadband.clamp(0.0, 0.9) as f64;
    if r <= 1.0 && r >= 1.0 - dead {
        return scale.clamp(1.0, 4096.0);
    }
    let centre = 1.0 - dead * 0.5;
    let f = (r.max(1e-6) / centre).sqrt() as f32;
    (scale * f.clamp(p.max_refine, p.max_coarsen)).clamp(1.0, 4096.0)
}

#[cfg(test)]
mod lod_scale_tests {
    use super::*;

    /// Toy load: drawn quads fall as 1/scale^2 (edge length in px shrinks with scale).
    fn load(scale: f32, base: f64) -> f64 {
        base / (scale as f64 * scale as f64)
    }

    #[test]
    fn converges_within_budget_band() {
        for base in [3.0e6, 5.0e7, 1.0e9] {
            let mut s = 1.0f32;
            for _ in 0..200 {
                s = next_lod_scale(s, load(s, base));
            }
            let q = load(s, base);
            assert!(q <= QUAD_BUDGET * 1.2 && q >= QUAD_BUDGET * 0.5, "base {base}: quads {q}");
        }
    }

    #[test]
    fn stable_inside_band() {
        let s = 7.0f32;
        assert_eq!(next_lod_scale(s, QUAD_BUDGET * 0.8), s);
        assert_eq!(next_lod_scale(s, QUAD_BUDGET), s);
    }

    #[test]
    fn clamps() {
        assert_eq!(next_lod_scale(1.0, 0.0), 1.0);
        assert_eq!(next_lod_scale(4096.0, 1e12), 4096.0);
    }

    #[test]
    fn direction_matches_load() {
        assert!(next_lod_scale(10.0, QUAD_BUDGET * 3.0) > 12.9);
        assert!(next_lod_scale(10.0, QUAD_BUDGET * 1.5) > 10.0);
        assert!(next_lod_scale(10.0, QUAD_BUDGET * 0.1) < 10.0);
    }
}

#[cfg(test)]
mod tile_error_tests {
    use super::*;

    #[test]
    fn error_quarters_per_level_step() {
        for l in 0..10 {
            let a = tile_error_px(1024.0, l, 24, 0.01);
            let b = tile_error_px(1024.0, l + 1, 24, 0.01);
            assert!(a > 0.0 && ((b / a) - 0.25).abs() < 1e-5, "level {l}: {a} {b}");
        }
    }

    #[test]
    fn zero_at_finest_flat_or_degenerate() {
        assert_eq!(tile_error_px(512.0, 24, 24, 0.5), 0.0);
        assert_eq!(tile_error_px(512.0, 30, 24, 0.5), 0.0);
        assert_eq!(tile_error_px(512.0, 3, 24, 0.0), 0.0);
        assert_eq!(tile_error_px(0.0, 3, 24, 0.5), 0.0);
        assert_eq!(tile_error_px(f32::NAN, 3, 24, 0.5), 0.0);
    }

    #[test]
    fn monotone_in_edge_length_and_curvature() {
        let mut prev = 0.0;
        for e in [1.0f32, 4.0, 16.0, 64.0, 256.0] {
            let v = tile_error_px(e, 2, 24, 0.02);
            assert!(v > prev);
            prev = v;
        }
        assert!(tile_error_px(64.0, 2, 24, 0.04) > tile_error_px(64.0, 2, 24, 0.02));
    }

    #[test]
    fn matches_lod_choice_scale() {
        // lv_of picks ceil(log2(edge/target)): the chosen level keeps segments <= target px, so error <= curv * target^2 / 8.
        let (edge, target, curv) = (300.0f32, 4.0f32, 0.01f32);
        let l = (edge / target).log2().ceil() as u32;
        assert!(tile_error_px(edge, l, 24, curv) <= curv * target * target * 0.125 + 1e-6);
    }
}

#[cfg(test)]
mod level_hysteresis_tests {
    use super::*;

    fn plain(w: f32, cap: u32) -> u32 {
        (w.max(0.0).ceil() as u32).min(cap)
    }

    #[test]
    fn band_zero_equals_plain_level() {
        for i in 0..400 {
            let w = i as f32 * 0.05;
            for prev in 0..24 {
                assert_eq!(level_with_hysteresis(prev, w, 0.0, 24), plain(w, 24), "w {w} prev {prev}");
            }
        }
    }

    #[test]
    fn oscillation_inside_band_never_flips() {
        let mut lv = 5;
        let mut flips = 0;
        for i in 0..200 {
            let w = 4.9 + if i % 2 == 0 { 0.2 } else { -0.2 }; // straddles the 5 -> 6 edge
            let n = level_with_hysteresis(lv, w, 0.3, 24);
            flips += (n != lv) as u32;
            lv = n;
        }
        assert_eq!(flips, 0);
        // without hysteresis the same input flips every frame
        let mut lp = 5;
        let mut f0 = 0;
        for i in 0..200 {
            let w = 4.9 + if i % 2 == 0 { 0.2 } else { -0.2 };
            let n = level_with_hysteresis(lp, w, 0.0, 24);
            f0 += (n != lp) as u32;
            lp = n;
        }
        assert!(f0 > 100);
    }

    #[test]
    fn jump_outside_band_flips_once_then_holds() {
        let mut lv = 5;
        lv = level_with_hysteresis(lv, 8.4, 0.3, 24);
        assert_eq!(lv, 9);
        for _ in 0..10 {
            assert_eq!(level_with_hysteresis(lv, 8.4, 0.3, 24), 9);
        }
    }

    #[test]
    fn shared_edge_same_inputs_same_level_and_cap_nan_safe() {
        for prev in 0..30 {
            for i in 0..100 {
                let w = i as f32 * 0.31;
                assert_eq!(level_with_hysteresis(prev, w, 0.25, 12), level_with_hysteresis(prev, w, 0.25, 12));
                assert!(level_with_hysteresis(prev, w, 0.25, 12) <= 12);
            }
        }
        assert_eq!(level_with_hysteresis(3, f32::NAN, 0.3, 24), 0);
        assert_eq!(level_with_hysteresis(0, -2.0, f32::NAN, 24), 0);
    }
}

#[cfg(test)]
mod pop_score_tests {
    use super::*;

    #[test]
    fn identical_frames_score_zero() {
        let l = [3u32, 5, 7, 7];
        assert_eq!(pop_score(&l, &l, &[10.0, 20.0, 30.0, 40.0]), 0.0);
        assert_eq!(pop_score(&[], &[], &[]), 0.0);
    }

    #[test]
    fn one_level_change_scores_its_area() {
        assert_eq!(pop_score(&[3, 5], &[4, 5], &[12.5, 99.0]), 12.5);
        assert_eq!(pop_score(&[4, 5], &[3, 5], &[12.5, 99.0]), 12.5);
        assert_eq!(pop_score(&[3], &[6], &[2.0]), 6.0);
    }

    #[test]
    fn order_independent() {
        let (p, c, a) = ([1u32, 4, 6, 2, 9], [2u32, 4, 3, 2, 8], [5.0f32, 7.0, 11.0, 13.0, 17.0]);
        let base = pop_score(&p, &c, &a);
        let idx = [3usize, 0, 4, 2, 1];
        let pp: Vec<u32> = idx.iter().map(|&i| p[i]).collect();
        let cc: Vec<u32> = idx.iter().map(|&i| c[i]).collect();
        let aa: Vec<f32> = idx.iter().map(|&i| a[i]).collect();
        assert_eq!(pop_score(&pp, &cc, &aa), base);
        assert_eq!(base, 5.0 + 33.0 + 17.0);
    }

    #[test]
    fn ignores_bad_areas_and_length_mismatch() {
        assert_eq!(pop_score(&[1, 1, 1], &[2, 2, 2], &[f32::NAN, -4.0, 3.0]), 3.0);
        assert_eq!(pop_score(&[1, 1, 1], &[2, 2], &[1.0, 1.0, 1.0]), 2.0);
    }
}

#[cfg(test)]
mod micro_raster_cost_tests {
    use super::*;

    const M: RasterCostModel = RasterCostModel::DEFAULT;

    #[test]
    fn wins_for_pixel_sized_quads_loses_for_big_ones() {
        for a in [0.5f32, 1.0, 2.0] {
            assert!(micro_raster_wins(a, 2.0e6, &M), "area {a}");
        }
        for a in [8.0f32, 16.0, 64.0] {
            assert!(!micro_raster_wins(a, 2.0e6, &M), "area {a}");
        }
    }

    #[test]
    fn single_crossover_monotone_in_quad_size() {
        let mut was_loss = false;
        let mut a = 1.0f32;
        while a < 200.0 {
            let w = micro_raster_wins(a, 1.0e6, &M);
            assert!(!(was_loss && w), "flipped back to a win at {a}");
            was_loss |= !w;
            a += 0.25;
        }
        assert!(was_loss);
    }

    #[test]
    fn few_quads_never_pay_the_fixed_cost() {
        assert!(!micro_raster_wins(1.0, 1000.0, &M));
        assert!(micro_raster_wins(1.0, 1.0e6, &M));
    }

    #[test]
    fn bad_inputs_do_not_win() {
        assert!(!micro_raster_wins(f32::NAN, 1.0e6, &M));
        assert!(!micro_raster_wins(0.0, 1.0e6, &M));
        assert!(!micro_raster_wins(1.0, f64::NAN, &M));
        assert!(!micro_raster_wins(1.0, -5.0, &M));
    }
}

#[cfg(test)]
mod budget_v2_tests {
    use super::*;

    const P: BudgetParams = BudgetParams::DEFAULT;

    fn load(scale: f32, base: f64) -> f64 {
        base / (scale as f64 * scale as f64)
    }

    fn frames_to_band(base: f64, v2: bool) -> usize {
        let mut s = 1.0f32;
        for i in 0..300 {
            let q = load(s, base);
            if q <= QUAD_BUDGET * 1.2 && q >= QUAD_BUDGET * 0.6 && i > 0 {
                return i;
            }
            s = if v2 { next_lod_scale_v2(s, q, 0.0, &P) } else { next_lod_scale(s, q) };
        }
        300
    }

    #[test]
    fn converges_in_fewer_frames_than_v1() {
        for base in [3.0e6, 5.0e7, 1.0e9] {
            let (a, b) = (frames_to_band(base, true), frames_to_band(base, false));
            assert!(a < b && a < 300, "base {base}: v2 {a} v1 {b}");
        }
    }

    #[test]
    fn per_frame_ratio_is_limited() {
        for (q, ms) in [(1e12, 0.0f32), (0.0, 0.0), (5e6, 0.0), (1.0, 1000.0)] {
            let n = next_lod_scale_v2(10.0, q, ms, &BudgetParams { gpu_ms_budget: 8.0, ..P });
            assert!(n <= 10.0 * P.max_coarsen + 1e-4 && n >= 10.0 * P.max_refine - 1e-4, "q {q}: {n}");
        }
    }

    #[test]
    fn stable_inside_band_and_clamps() {
        let s = 7.0f32;
        for r in [0.8, 0.9, 1.0] {
            assert_eq!(next_lod_scale_v2(s, QUAD_BUDGET * r, 0.0, &P), s);
        }
        assert_eq!(next_lod_scale_v2(1.0, 0.0, 0.0, &P), 1.0);
        assert_eq!(next_lod_scale_v2(4096.0, 1e12, 0.0, &P), 4096.0);
        assert_eq!(next_lod_scale_v2(3.0, f64::NAN, 0.0, &P), 3.0);
        assert!(next_lod_scale_v2(f32::NAN, 1e6, 0.0, &P).is_nan());
    }

    #[test]
    fn gpu_time_over_budget_coarsens_even_with_few_quads() {
        let p = BudgetParams { gpu_ms_budget: 8.0, ..P };
        assert!(next_lod_scale_v2(5.0, QUAD_BUDGET * 0.5, 16.0, &p) > 5.0);
        assert!(next_lod_scale_v2(5.0, QUAD_BUDGET * 0.5, 0.0, &p) < 5.0);
        assert!(next_lod_scale_v2(5.0, QUAD_BUDGET * 0.5, 16.0, &P) < 5.0, "gpu term off when budget is 0");
    }

    #[test]
    fn settles_when_the_load_model_is_off() {
        for exp in [1.5f64, 2.5] {
            let mut s = 1.0f32;
            let mut last = s;
            for _ in 0..300 {
                last = s;
                let q = 2.0e8 / (s as f64).powf(exp);
                s = next_lod_scale_v2(s, q, 0.0, &P);
            }
            assert!((s - last).abs() / s < 0.02, "exp {exp}: {last} -> {s}");
        }
    }
}
