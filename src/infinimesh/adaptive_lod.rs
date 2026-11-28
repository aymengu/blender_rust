//! Screen-space level-of-detail control: quad-budget feedback, per-tile error, level hysteresis, pop score and the
//! raster cost model.
//!
//! Migrated from Infinimesh `src/main.rs` (part A of the LOD logic; the SAGE level allocator follows in a later step).
//! Formulas and constants are unchanged.

use super::displacement::*;
use super::patch::*;

/// Quad-budget feedback: coarsen fast when far over budget, slowly when slightly over, refine slowly when well under.
pub fn next_lod_scale(scale: f32, drawn_quads: f64) -> f32 {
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
pub fn tile_error_px(edge_px: f32, level: u32, lmax: u32, curv: f32) -> f32 {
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
pub fn level_with_hysteresis(prev: u32, want: f32, band: f32, cap: u32) -> u32 {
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
pub fn pop_score(prev_levels: &[u32], cur_levels: &[u32], areas_px: &[f32]) -> f32 {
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
pub struct RasterCostModel {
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
pub fn micro_raster_wins(avg_quad_px: f32, quads: f64, m: &RasterCostModel) -> bool {
    let (hw, cs) = m.costs(avg_quad_px, quads);
    cs < hw
}

/// GPU cull+draw time (ms) the v2 controller steers to when timestamps are available (half of a 60 Hz frame).
pub const GPU_MS_BUDGET: f32 = 8.0;

/// Parameters of `next_lod_scale_v2`. `gpu_ms_budget` 0 turns the GPU-time term off.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct BudgetParams {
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
pub fn next_lod_scale_v2(scale: f32, drawn_quads: f64, gpu_ms: f32, p: &BudgetParams) -> f32 {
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

// ---- per-patch self info, visual importance, residency and upload planning (Infinimesh main.rs) ----

/// SAGE: what a patch knows about itself. `geom_err` = approximation error in px-normalised units (see `patch_geom_error`),
/// `disp_max` = largest stored displacement (like `dmax`), `curvature` = bending measure, `uncertainty` 0..255 (how much the
/// numbers above may be stale or estimated), `tile_state` 0 none / 1 resident / 2 dirty / 3 stale, `age_frames` frames since the
/// record was refreshed (saturating). Phase 1 CPU model, not wired.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatchSelfInfo {
    geom_err: f32,
    disp_max: f32,
    curvature: f32,
    uncertainty: u8,
    tile_state: u8,
    age_frames: u16,
}

/// Fixed 16-byte layout: w0 = geom_err f16 | disp_max f16 << 16; w1 = curvature f16 | uncertainty << 16 | tile_state << 24;
/// w2 = age_frames; w3 = 0 (reserved). Floats are clamped to 0..=65504 and NaN becomes 0; tile_state is masked to 2 bits.
#[allow(dead_code)]
pub fn pack_self_info(i: &PatchSelfInfo) -> [u32; 4] {
    let h = |v: f32| -> u32 { f32_to_f16(if v.is_finite() { v.clamp(0.0, 65504.0) } else if v == f32::INFINITY { 65504.0 } else { 0.0 }) as u32 };
    [
        h(i.geom_err) | (h(i.disp_max) << 16),
        h(i.curvature) | ((i.uncertainty as u32) << 16) | (((i.tile_state & 3) as u32) << 24),
        i.age_frames as u32,
        0,
    ]
}

#[allow(dead_code)]
pub fn unpack_self_info(w: &[u32; 4]) -> PatchSelfInfo {
    PatchSelfInfo {
        geom_err: f16_to_f32((w[0] & 0xffff) as u16),
        disp_max: f16_to_f32((w[0] >> 16) as u16),
        curvature: f16_to_f32((w[1] & 0xffff) as u16),
        uncertainty: ((w[1] >> 16) & 0xff) as u8,
        tile_state: ((w[1] >> 24) & 3) as u8,
        age_frames: (w[2] & 0xffff) as u16,
    }
}

/// Age after one more frame: saturates at u16::MAX instead of wrapping.
#[allow(dead_code)]
pub fn age_self_info(i: &mut PatchSelfInfo) {
    i.age_frames = i.age_frames.saturating_add(1);
}

/// SAGE visual importance in [0, 1] of a patch: how much extra detail on it would be noticed. Own formula:
/// area term a/(a+500) (screen area in px^2, saturating), shape term 0.4 + 0.6 * (0.5 silhouette + 0.5 k/(k+1)) with k = curvature,
/// motion term 0.5 + 0.5 / (1 + motion_px / 16) (fast motion hides fine detail), centre term 1 - 0.5 * centre_dist
/// (0 = screen centre, 1 = corner). Inputs are clamped to their ranges; any non-finite input gives 0. Not wired.
#[allow(dead_code)]
pub fn visual_importance(screen_area_px: f32, silhouette: f32, curvature: f32, motion_px: f32, centre_dist: f32) -> f32 {
    if ![screen_area_px, silhouette, curvature, motion_px, centre_dist].iter().all(|v| v.is_finite()) {
        return 0.0;
    }
    let a = screen_area_px.max(0.0);
    let k = curvature.max(0.0);
    let area = a / (a + 500.0);
    let shape = 0.4 + 0.6 * (0.5 * silhouette.clamp(0.0, 1.0) + 0.5 * k / (k + 1.0));
    let motion = 0.5 + 0.5 / (1.0 + motion_px.max(0.0) / 16.0);
    let centre = 1.0 - 0.5 * centre_dist.clamp(0.0, 1.0);
    (area * shape * motion * centre).clamp(0.0, 1.0)
}

/// The four factors whose product is `visual_importance` (inspector data: why a patch got its priority).
/// `limiting` names the smallest factor, i.e. what holds the importance down: 0 area, 1 shape, 2 motion, 3 centre.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriorityFactors {
    area: f32,
    shape: f32,
    motion: f32,
    centre: f32,
    limiting: u8,
}

/// Same inputs, clamping and formula as `visual_importance`, but returns the factors. All factors are in [0, 1]; any
/// non-finite input gives all zeros (limiting = 0). Their product (clamped to [0, 1]) equals `visual_importance`.
#[allow(dead_code)]
pub fn explain_priority(screen_area_px: f32, silhouette: f32, curvature: f32, motion_px: f32, centre_dist: f32) -> PriorityFactors {
    if ![screen_area_px, silhouette, curvature, motion_px, centre_dist].iter().all(|v| v.is_finite()) {
        return PriorityFactors { area: 0.0, shape: 0.0, motion: 0.0, centre: 0.0, limiting: 0 };
    }
    let a = screen_area_px.max(0.0);
    let k = curvature.max(0.0);
    let area = a / (a + 500.0);
    let shape = 0.4 + 0.6 * (0.5 * silhouette.clamp(0.0, 1.0) + 0.5 * k / (k + 1.0));
    let motion = 0.5 + 0.5 / (1.0 + motion_px.max(0.0) / 16.0);
    let centre = 1.0 - 0.5 * centre_dist.clamp(0.0, 1.0);
    let f = [area, shape, motion, centre];
    let limiting = (0..4).fold(0, |b, i| if f[i] < f[b] { i } else { b }) as u8;
    PriorityFactors { area, shape, motion, centre, limiting }
}

/// SAGE memory residency: which tiles stay resident under `memory_budget` bytes, every tile costing `tile_bytes`. Tiles with
/// `tile_state == 0` (no tile) are never resident; dirty tiles (state 2, unsaved edits) are always kept, even when they alone
/// exceed the budget (the caller sees that through the returned flags); the remaining budget goes to the other tiles in order of
/// `importance * disp_max`, ties by lower index. Output length = min(infos, importance). Not wired.
#[allow(dead_code)]
pub fn plan_residency(infos: &[PatchSelfInfo], importance: &[f32], tile_bytes: u64, memory_budget: u64) -> Vec<bool> {
    let n = infos.len().min(importance.len());
    let mut keep = vec![false; n];
    let mut used = 0u64;
    for i in 0..n {
        if infos[i].tile_state == 2 {
            keep[i] = true;
            used = used.saturating_add(tile_bytes);
        }
    }
    let mut cand: Vec<(usize, f32)> = (0..n)
        .filter(|&i| infos[i].tile_state != 0 && infos[i].tile_state != 2)
        .map(|i| {
            let v = importance[i] * infos[i].disp_max;
            (i, if v.is_finite() { v } else { 0.0 })
        })
        .collect();
    cand.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    for (i, _) in cand {
        if used.saturating_add(tile_bytes) > memory_budget {
            break;
        }
        keep[i] = true;
        used += tile_bytes;
    }
    keep
}

/// SAGE: a tile waiting for upload.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct UploadItem {
    importance: f32,
    age_frames: u16,
    bytes: u64,
}

/// SAGE bandwidth plan for one frame: indices of the tiles to upload within `bytes_budget`, in upload order. Priority is
/// `importance * (1 + age)`. Starvation guard: items with `age >= age_cap` go first (oldest first) so nothing waits forever; if a
/// starved item alone is larger than the budget it is still sent when nothing else was chosen (one over-budget item per frame).
/// Items that do not fit are skipped and smaller ones may still fill the budget. NaN priority counts as 0. Not wired.
#[allow(dead_code)]
pub fn plan_uploads(items: &[UploadItem], bytes_budget: u64, age_cap: u16) -> Vec<usize> {
    let prio = |i: usize| {
        let p = items[i].importance * (1.0 + items[i].age_frames as f32);
        if p.is_finite() { p } else { 0.0 }
    };
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| {
        let (sa, sb) = (items[a].age_frames >= age_cap, items[b].age_frames >= age_cap);
        sb.cmp(&sa)
            .then_with(|| if sa && sb { items[b].age_frames.cmp(&items[a].age_frames) } else { std::cmp::Ordering::Equal })
            .then_with(|| prio(b).partial_cmp(&prio(a)).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.cmp(&b))
    });
    let (mut out, mut used) = (Vec::new(), 0u64);
    for &i in &order {
        if used.saturating_add(items[i].bytes) <= bytes_budget {
            used += items[i].bytes;
            out.push(i);
        }
    }
    if out.is_empty() {
        if let Some(&i) = order.iter().find(|&&i| items[i].age_frames >= age_cap) {
            out.push(i);
        }
    }
    out
}

#[cfg(test)]
mod self_info_tests {
    use super::*;

    fn info() -> PatchSelfInfo {
        PatchSelfInfo { geom_err: 0.125, disp_max: 3.5, curvature: 0.75, uncertainty: 200, tile_state: 2, age_frames: 1234 }
    }

    #[test]
    fn round_trip_is_exact_for_f16_representable_values() {
        let i = info();
        assert_eq!(unpack_self_info(&pack_self_info(&i)), i);
    }

    #[test]
    fn round_trip_is_within_f16_precision() {
        let i = PatchSelfInfo { geom_err: 0.1234, disp_max: 17.3, curvature: 0.0371, ..info() };
        let o = unpack_self_info(&pack_self_info(&i));
        for (a, b) in [(i.geom_err, o.geom_err), (i.disp_max, o.disp_max), (i.curvature, o.curvature)] {
            assert!((a - b).abs() <= a * 1.0e-3 + 1e-6, "{a} {b}");
        }
    }

    #[test]
    fn age_saturates_and_reserved_word_is_zero() {
        let mut i = PatchSelfInfo { age_frames: u16::MAX - 1, ..info() };
        age_self_info(&mut i);
        age_self_info(&mut i);
        assert_eq!(i.age_frames, u16::MAX);
        let w = pack_self_info(&i);
        assert_eq!(w[2], u16::MAX as u32);
        assert_eq!(w[3], 0);
    }

    #[test]
    fn bad_floats_and_wide_state_are_sanitised() {
        let i = PatchSelfInfo { geom_err: f32::NAN, disp_max: -4.0, curvature: f32::INFINITY, tile_state: 7, ..info() };
        let o = unpack_self_info(&pack_self_info(&i));
        assert_eq!(o.geom_err, 0.0);
        assert_eq!(o.disp_max, 0.0);
        assert_eq!(o.curvature, 65504.0);
        assert_eq!(o.tile_state, 3);
        assert_eq!(o.uncertainty, 200);
    }
}

#[cfg(test)]
mod visual_importance_tests {
    use super::*;

    fn vi(a: f32, s: f32, k: f32, m: f32, c: f32) -> f32 {
        visual_importance(a, s, k, m, c)
    }

    #[test]
    fn monotone_in_area_silhouette_and_curvature() {
        let mut last = -1.0;
        for a in [0.0, 1.0, 10.0, 100.0, 1e3, 1e5, 1e9] {
            let v = vi(a, 0.5, 1.0, 0.0, 0.0);
            assert!(v >= last);
            last = v;
        }
        assert!(vi(1e3, 1.0, 1.0, 0.0, 0.0) > vi(1e3, 0.0, 1.0, 0.0, 0.0));
        assert!(vi(1e3, 0.5, 5.0, 0.0, 0.0) > vi(1e3, 0.5, 0.0, 0.0, 0.0));
    }

    #[test]
    fn decreases_with_centre_distance_and_motion() {
        assert!(vi(1e3, 0.5, 1.0, 0.0, 1.0) < vi(1e3, 0.5, 1.0, 0.0, 0.0));
        assert!(vi(1e3, 0.5, 1.0, 64.0, 0.0) < vi(1e3, 0.5, 1.0, 0.0, 0.0));
        assert!(vi(1e3, 0.5, 1.0, 1e6, 0.0) > 0.0, "motion never removes importance entirely");
    }

    #[test]
    fn bounded_and_bad_input_is_zero() {
        for a in [0.0, 5.0, 1e12] {
            let v = vi(a, 1.0, 1e6, 0.0, 0.0);
            assert!((0.0..=1.0).contains(&v));
        }
        assert_eq!(vi(0.0, 1.0, 1.0, 0.0, 0.0), 0.0);
        assert_eq!(vi(f32::NAN, 0.5, 1.0, 0.0, 0.0), 0.0);
        assert_eq!(vi(100.0, 0.5, f32::INFINITY, 0.0, 0.0), 0.0);
        assert_eq!(vi(-5.0, 0.5, 1.0, -3.0, 9.0), 0.0);
    }
}

#[cfg(test)]
mod explain_priority_tests {
    use super::*;

    #[test]
    fn product_equals_visual_importance_on_a_grid() {
        for &a in &[0.0f32, 1.0, 50.0, 500.0, 1e5] {
            for &s in &[0.0f32, 0.5, 1.0] {
                for &k in &[0.0f32, 0.3, 5.0] {
                    for &mo in &[0.0f32, 4.0, 200.0] {
                        for &c in &[0.0f32, 0.7, 1.0] {
                            let f = explain_priority(a, s, k, mo, c);
                            let imp = visual_importance(a, s, k, mo, c);
                            assert!(((f.area * f.shape * f.motion * f.centre).clamp(0.0, 1.0) - imp).abs() < 1e-6);
                            for v in [f.area, f.shape, f.motion, f.centre] {
                                assert!((0.0..=1.0).contains(&v), "{f:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn limiting_factor_and_non_finite() {
        // tiny patch: area limits; huge patch at a corner moving fast: motion (0.5..) or centre limits, never area
        assert_eq!(explain_priority(1.0, 1.0, 1.0, 0.0, 0.0).limiting, 0);
        assert_ne!(explain_priority(1e6, 1.0, 1.0, 1000.0, 0.0).limiting, 0);
        let z = explain_priority(f32::NAN, 0.0, 0.0, 0.0, 0.0);
        assert_eq!((z.area, z.shape, z.motion, z.centre), (0.0, 0.0, 0.0, 0.0));
    }
}

#[cfg(test)]
mod residency_tests {
    use super::*;

    fn inf(state: u8, dmax: f32) -> PatchSelfInfo {
        PatchSelfInfo { geom_err: 0.0, disp_max: dmax, curvature: 0.0, uncertainty: 0, tile_state: state, age_frames: 0 }
    }

    #[test]
    fn budget_is_respected_and_best_value_wins() {
        let infos = [inf(1, 1.0), inf(1, 5.0), inf(1, 3.0), inf(1, 4.0)];
        let imp = [1.0; 4];
        let k = plan_residency(&infos, &imp, 100, 250);
        assert_eq!(k, vec![false, true, false, true]);
        assert_eq!(k.iter().filter(|&&b| b).count() as u64 * 100 <= 250, true);
    }

    #[test]
    fn importance_scales_the_value() {
        let infos = [inf(1, 5.0), inf(1, 1.0)];
        assert_eq!(plan_residency(&infos, &[0.1, 1.0], 10, 10), vec![false, true]);
    }

    #[test]
    fn dirty_tiles_are_always_kept_even_over_budget() {
        let infos = [inf(2, 0.0), inf(2, 0.0), inf(1, 9.0)];
        let k = plan_residency(&infos, &[0.0, 0.0, 1.0], 100, 150);
        assert_eq!(k, vec![true, true, false]);
    }

    #[test]
    fn no_tile_is_never_resident_and_lengths_are_min() {
        let infos = [inf(0, 9.0), inf(3, 1.0), inf(1, 1.0)];
        let k = plan_residency(&infos, &[1.0, 1.0], 1, 100);
        assert_eq!(k, vec![false, true]);
        // Equal value: the lower index wins the single slot.
        assert_eq!(plan_residency(&infos, &[1.0, 1.0, 1.0], 1, 1), vec![false, true, false]);
        // A NaN importance counts as value 0, so the finite one wins.
        assert_eq!(plan_residency(&infos, &[1.0, f32::NAN, 1.0], 1, 1), vec![false, false, true]);
    }
}

#[cfg(test)]
mod upload_plan_tests {
    use super::*;

    fn it(importance: f32, age: u16, bytes: u64) -> UploadItem {
        UploadItem { importance, age_frames: age, bytes }
    }

    #[test]
    fn budget_is_respected_and_order_follows_priority() {
        let items = [it(1.0, 0, 100), it(5.0, 0, 100), it(3.0, 0, 100)];
        assert_eq!(plan_uploads(&items, 250, 1000), vec![1, 2]);
        assert_eq!(plan_uploads(&items, 1000, 1000), vec![1, 2, 0]);
    }

    #[test]
    fn age_raises_priority() {
        let items = [it(1.0, 9, 10), it(2.0, 0, 10)];
        assert_eq!(plan_uploads(&items, 10, 1000), vec![0]);
    }

    #[test]
    fn starved_tiles_go_first_and_eventually_get_uploaded() {
        let items = [it(100.0, 0, 10), it(0.0, 50, 10), it(100.0, 0, 10)];
        assert_eq!(plan_uploads(&items, 10, 50), vec![1]);
        // A starved tile larger than the budget is still sent alone.
        let big = [it(1.0, 0, 5), it(0.0, 80, 500)];
        assert_eq!(plan_uploads(&big, 100, 50), vec![0]);
        let only = [it(1.0, 0, 600), it(0.0, 80, 500)];
        assert_eq!(plan_uploads(&only, 100, 50), vec![1]);
    }

    #[test]
    fn small_items_fill_after_a_skipped_big_one_and_empty_is_empty() {
        let items = [it(9.0, 0, 90), it(1.0, 0, 10), it(f32::NAN, 0, 5)];
        assert_eq!(plan_uploads(&items, 20, 1000), vec![1, 2]);
        assert!(plan_uploads(&[], 100, 10).is_empty());
    }
}
