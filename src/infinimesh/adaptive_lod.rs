//! Screen-space level-of-detail control: quad-budget feedback, per-tile error, level hysteresis, pop score and the
//! raster cost model.
//!
//! Migrated from Infinimesh `src/main.rs` (part A of the LOD logic; the SAGE level allocator follows in a later step).
//! Formulas and constants are unchanged.

use glam::Vec3;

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

// ---- SAGE level allocation (Infinimesh main.rs) ----

/// Quads a patch costs at subdivision `level`: 4^level.
#[allow(dead_code)]
pub fn level_quads(level: u32) -> f64 {
    4f64.powi(level.min(30) as i32)
}

/// SAGE error model: approximation error (px-normalised, `info.geom_err` is the error at level 0) halves per level and stops
/// improving at `TILE_LEVEL`, because detail below the stored tile resolution is interpolated, not real. Bad values give 0.
#[allow(dead_code)]
pub fn geom_err_at_level(info: &PatchSelfInfo, level: u32) -> f32 {
    geom_err_at_level_decay(info, level, 0.5)
}

/// `geom_err_at_level` with the per-level error ratio `decay` (0.5 = the SAGE default, 0.25 = ideal chord error, close to 1 =
/// error that refinement barely removes, see the measured values in docs/DECISIONS.md). `decay` is clamped to 0.01..=1, NaN
/// counts as 0.5.
#[allow(dead_code)]
pub fn geom_err_at_level_decay(info: &PatchSelfInfo, level: u32, decay: f32) -> f32 {
    let e = effective_geom_err(info);
    if e == 0.0 {
        return 0.0;
    }
    let d = if decay.is_nan() { 0.5 } else { decay.clamp(0.01, 1.0) };
    e * d.powi(level.min(TILE_LEVEL as u32) as i32)
}

/// SAGE: `geom_err` made conservative for records that may be wrong. Factor 1 + 0.5 * u + 0.5 * a with u = uncertainty / 255 and
/// a = age_frames / (age_frames + 64) (saturating), so 1.0 for a fresh exact record and at most 2.0. Bad `geom_err` gives 0.
#[allow(dead_code)]
pub fn effective_geom_err(info: &PatchSelfInfo) -> f32 {
    if !(info.geom_err.is_finite() && info.geom_err > 0.0) {
        return 0.0;
    }
    let u = info.uncertainty as f32 / 255.0;
    let a = info.age_frames as f32 / (info.age_frames as f32 + 64.0);
    info.geom_err * (1.0 + 0.5 * u + 0.5 * a)
}

/// Importance-weighted error removed by going from `level` to `level + 1`. 0 at or beyond `TILE_LEVEL`; negative or
/// non-finite importance counts as 0.
#[allow(dead_code)]
pub fn refine_gain(info: &PatchSelfInfo, level: u32, importance: f32) -> f32 {
    refine_gain_decay(info, level, importance, 0.5)
}

/// `refine_gain` with an explicit error `decay`.
#[allow(dead_code)]
pub fn refine_gain_decay(info: &PatchSelfInfo, level: u32, importance: f32, decay: f32) -> f32 {
    let w = if importance.is_finite() { importance.max(0.0) } else { 0.0 };
    w * (geom_err_at_level_decay(info, level, decay) - geom_err_at_level_decay(info, level + 1, decay))
}

/// Marginal utility of one more level: `refine_gain` per extra quad (4^(level+1) - 4^level). The allocator refines the patch
/// with the highest value first.
#[allow(dead_code)]
pub fn refine_utility(info: &PatchSelfInfo, level: u32, importance: f32) -> f64 {
    refine_utility_decay(info, level, importance, 0.5)
}

/// `refine_utility` with an explicit error `decay`.
#[allow(dead_code)]
pub fn refine_utility_decay(info: &PatchSelfInfo, level: u32, importance: f32, decay: f32) -> f64 {
    refine_gain_decay(info, level, importance, decay) as f64 / (level_quads(level + 1) - level_quads(level))
}

/// SAGE allocator input: what the patch knows about itself, its visual importance (0..1) and camera distance (world units).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct SagePatch {
    info: PatchSelfInfo,
    importance: f32,
    distance: f32,
}

/// Total quads of a level assignment.
#[allow(dead_code)]
pub fn levels_quads(levels: &[u32]) -> f64 {
    levels.iter().map(|&l| level_quads(l)).sum()
}

/// Importance-weighted geometric error of a level assignment (the quantity SAGE minimises). Bad importance counts as 0.
#[allow(dead_code)]
pub fn weighted_error(patches: &[SagePatch], levels: &[u32]) -> f64 {
    patches
        .iter()
        .zip(levels)
        .map(|(p, &l)| {
            let w = if p.importance.is_finite() { p.importance.max(0.0) } else { 0.0 };
            w as f64 * geom_err_at_level(&p.info, l) as f64
        })
        .sum()
}

/// Heap entry: refine `idx` from `level` to `level + 1`. Highest utility first, ties go to the lower index (deterministic).
pub struct RefineStep {
    utility: f64,
    idx: usize,
    level: u32,
}

impl PartialEq for RefineStep {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == std::cmp::Ordering::Equal
    }
}

impl Eq for RefineStep {}

impl PartialOrd for RefineStep {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for RefineStep {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.utility.total_cmp(&o.utility).then(o.idx.cmp(&self.idx))
    }
}

/// SAGE greedy allocator: every patch starts at level 0 (1 quad each, the floor), then the step with the best
/// `refine_utility` (error removed per extra quad) is taken while it fits in `quad_budget`. A step that does not fit is dropped
/// for that patch only, cheaper steps elsewhere still run. Levels never exceed `TILE_LEVEL`. If even level 0 everywhere exceeds
/// the budget, all levels are 0. Deterministic. Not wired.
#[allow(dead_code)]
pub fn allocate_levels(patches: &[SagePatch], quad_budget: f64) -> Vec<u32> {
    allocate_levels_decay(patches, quad_budget, 0.5)
}

/// `allocate_levels` with an explicit per-level error `decay` (see `geom_err_at_level_decay`). With decay 0.5 the result is
/// identical to `allocate_levels`. Not wired.
#[allow(dead_code)]
pub fn allocate_levels_decay(patches: &[SagePatch], quad_budget: f64, decay: f32) -> Vec<u32> {
    let mut levels = vec![0u32; patches.len()];
    let mut used = patches.len() as f64;
    let mut heap = std::collections::BinaryHeap::new();
    let push = |heap: &mut std::collections::BinaryHeap<RefineStep>, idx: usize, level: u32| {
        if level < TILE_LEVEL as u32 {
            let p = &patches[idx];
            let utility = refine_utility_decay(&p.info, level, p.importance, decay);
            if utility > 0.0 {
                heap.push(RefineStep { utility, idx, level });
            }
        }
    };
    for i in 0..patches.len() {
        push(&mut heap, i, 0);
    }
    while let Some(s) = heap.pop() {
        let extra = level_quads(s.level + 1) - level_quads(s.level);
        if used + extra <= quad_budget {
            used += extra;
            levels[s.idx] = s.level + 1;
            push(&mut heap, s.idx, s.level + 1);
        }
    }
    levels
}

/// SAGE error model with an irreducible floor: `floor = floor_frac * effective_geom_err` (floor_frac clamped 0..=1, NaN = 0) is
/// error no refinement removes (e.g. source-data noise); `err = floor + (e - floor) * decay^level`, level capped at `TILE_LEVEL`.
/// `floor_frac` 0 equals `geom_err_at_level_decay`. Bad `geom_err` gives 0.
#[allow(dead_code)]
pub fn geom_err_with_floor(info: &PatchSelfInfo, level: u32, decay: f32, floor_frac: f32) -> f32 {
    let e = effective_geom_err(info);
    if e == 0.0 {
        return 0.0;
    }
    let d = if decay.is_nan() { 0.5 } else { decay.clamp(0.01, 1.0) };
    let f = if floor_frac.is_nan() { 0.0 } else { floor_frac.clamp(0.0, 1.0) };
    let floor = f * e;
    floor + (e - floor) * d.powi(level.min(TILE_LEVEL as u32) as i32)
}

/// `allocate_levels_decay` on the floored error model, plus a stop rule: a refinement step whose importance-weighted gain is
/// below `min_gain` is never taken (that patch stops there; NaN `min_gain` counts as 0). With `floor_frac` 0 and `min_gain` 0
/// the result equals `allocate_levels_decay`. Budget is a hard limit. Deterministic. Not wired.
#[allow(dead_code)]
pub fn allocate_levels_floor(patches: &[SagePatch], quad_budget: f64, decay: f32, floor_frac: f32, min_gain: f32) -> Vec<u32> {
    let min_gain = if min_gain.is_nan() { 0.0 } else { min_gain };
    let mut levels = vec![0u32; patches.len()];
    let mut used = patches.len() as f64;
    let mut heap = std::collections::BinaryHeap::new();
    let push = |heap: &mut std::collections::BinaryHeap<RefineStep>, idx: usize, level: u32| {
        if level < TILE_LEVEL as u32 {
            let p = &patches[idx];
            let w = if p.importance.is_finite() { p.importance.max(0.0) } else { 0.0 };
            let gain = w * (geom_err_with_floor(&p.info, level, decay, floor_frac) - geom_err_with_floor(&p.info, level + 1, decay, floor_frac));
            let utility = gain as f64 / (level_quads(level + 1) - level_quads(level));
            if utility > 0.0 && gain >= min_gain {
                heap.push(RefineStep { utility, idx, level });
            }
        }
    };
    for i in 0..patches.len() {
        push(&mut heap, i, 0);
    }
    while let Some(s) = heap.pop() {
        let extra = level_quads(s.level + 1) - level_quads(s.level);
        if used + extra <= quad_budget {
            used += extra;
            levels[s.idx] = s.level + 1;
            push(&mut heap, s.idx, s.level + 1);
        }
    }
    levels
}

/// SAGE stop rule: smallest level `l` whose next refinement step removes at most `min_px` pixels of error, i.e.
/// `(err(l) - err(l+1)) * px_per_unit <= min_px` on the floored model (`geom_err_with_floor`). Capped at `TILE_LEVEL`; 0 for zero
/// error or a full floor (`floor_frac` 1). A non-finite `px_per_unit` counts as 0, a NaN `min_px` as 0.
/// Larger `min_px` never gives a larger level. Not wired.
#[allow(dead_code)]
pub fn stop_level(info: &PatchSelfInfo, decay: f32, floor_frac: f32, px_per_unit: f32, min_px: f32) -> u32 {
    let k = if px_per_unit.is_finite() { px_per_unit.max(0.0) } else { 0.0 };
    let m = if min_px.is_nan() { 0.0 } else { min_px };
    for l in 0..TILE_LEVEL as u32 {
        let gain = (geom_err_with_floor(info, l, decay, floor_frac) - geom_err_with_floor(info, l + 1, decay, floor_frac)) * k;
        if gain <= m {
            return l;
        }
    }
    TILE_LEVEL as u32
}

/// `allocate_levels_floor` (min_gain 0) with a per-patch level cap (`caps[i]`, clamped to `TILE_LEVEL`; a `caps` of another length
/// than `patches` means no caps). With every cap at `TILE_LEVEL` the result equals `allocate_levels_floor(.., 0.0)`. Budget is a
/// hard limit. Deterministic. Not wired.
#[allow(dead_code)]
pub fn allocate_levels_capped(patches: &[SagePatch], quad_budget: f64, decay: f32, floor_frac: f32, caps: &[u32]) -> Vec<u32> {
    let cap = |i: usize| if caps.len() == patches.len() { caps[i].min(TILE_LEVEL as u32) } else { TILE_LEVEL as u32 };
    let mut levels = vec![0u32; patches.len()];
    let mut used = patches.len() as f64;
    let mut heap = std::collections::BinaryHeap::new();
    let push = |heap: &mut std::collections::BinaryHeap<RefineStep>, idx: usize, level: u32| {
        if level < cap(idx) {
            let p = &patches[idx];
            let w = if p.importance.is_finite() { p.importance.max(0.0) } else { 0.0 };
            let gain = w * (geom_err_with_floor(&p.info, level, decay, floor_frac) - geom_err_with_floor(&p.info, level + 1, decay, floor_frac));
            let utility = gain as f64 / (level_quads(level + 1) - level_quads(level));
            if utility > 0.0 {
                heap.push(RefineStep { utility, idx, level });
            }
        }
    };
    for i in 0..patches.len() {
        push(&mut heap, i, 0);
    }
    while let Some(s) = heap.pop() {
        let extra = level_quads(s.level + 1) - level_quads(s.level);
        if used + extra <= quad_budget {
            used += extra;
            levels[s.idx] = s.level + 1;
            push(&mut heap, s.idx, s.level + 1);
        }
    }
    levels
}

/// Utility margin factor of `allocate_levels_stable`: a step must clear the allocator's marginal utility by this factor.
pub const STABLE_MARGIN: f64 = 1.0;

/// SAGE temporal stability. `lambda` = the lowest `refine_utility` the plain allocator accepted (its price per quad). A patch
/// moves from its `prev` level toward the plain target by at most `max_step` levels per frame, and only with a utility margin:
/// going up needs the step's utility >= lambda * (1 + STABLE_MARGIN), going down needs the undone step's utility
/// < lambda / (1 + STABLE_MARGIN); otherwise it holds `prev`. The budget stays a hard limit: if holding overshoots
/// `quad_budget`, the steps with the lowest utility are undone first, even if that breaks `max_step`; spare budget is filled
/// with the best steps toward the target (within `max_step`, margin ignored). `prev` of a different
/// length than `patches` is ignored (plain allocation). Deterministic. Not wired.
#[allow(dead_code)]
pub fn allocate_levels_stable(prev: &[u32], patches: &[SagePatch], quad_budget: f64, max_step: u32) -> Vec<u32> {
    let target = allocate_levels(patches, quad_budget);
    if prev.len() != patches.len() {
        return target;
    }
    let util = |i: usize, l: u32| refine_utility(&patches[i].info, l, patches[i].importance);
    let lambda = (0..patches.len()).filter(|&i| target[i] > 0).map(|i| util(i, target[i] - 1)).fold(f64::INFINITY, f64::min);
    let lambda = if lambda.is_finite() { lambda } else { 0.0 };
    let mut levels: Vec<u32> = (0..patches.len())
        .map(|i| {
            let p = prev[i].min(TILE_LEVEL as u32);
            let cand = target[i].clamp(p.saturating_sub(max_step), (p + max_step).min(TILE_LEVEL as u32));
            if cand > p && util(i, p) >= lambda * (1.0 + STABLE_MARGIN) {
                cand
            } else if cand < p && util(i, p - 1) < lambda / (1.0 + STABLE_MARGIN) {
                cand
            } else {
                p
            }
        })
        .collect();
    let mut used = levels_quads(&levels).max(patches.len() as f64);
    if used > quad_budget {
        let mut heap = std::collections::BinaryHeap::new();
        let push = |heap: &mut std::collections::BinaryHeap<std::cmp::Reverse<RefineStep>>, idx: usize, level: u32| {
            if level > 0 {
                let p = &patches[idx];
                heap.push(std::cmp::Reverse(RefineStep { utility: refine_utility(&p.info, level - 1, p.importance), idx, level: level - 1 }));
            }
        };
        for i in 0..levels.len() {
            push(&mut heap, i, levels[i]);
        }
        while used > quad_budget {
            let Some(std::cmp::Reverse(s)) = heap.pop() else { break };
            used -= level_quads(s.level + 1) - level_quads(s.level);
            levels[s.idx] = s.level;
            push(&mut heap, s.idx, s.level);
        }
    }
    // Spare budget (held patches under-use it): fill toward the target with the best steps, still within `max_step` of prev.
    if used < quad_budget {
        let room = |i: usize, l: u32| l < target[i] && l < (prev[i].min(TILE_LEVEL as u32) + max_step).min(TILE_LEVEL as u32);
        let mut heap = std::collections::BinaryHeap::new();
        for i in 0..levels.len() {
            let u = util(i, levels[i]);
            if room(i, levels[i]) && u > 0.0 {
                heap.push(RefineStep { utility: u, idx: i, level: levels[i] });
            }
        }
        while let Some(s) = heap.pop() {
            let extra = level_quads(s.level + 1) - level_quads(s.level);
            if used + extra <= quad_budget {
                used += extra;
                levels[s.idx] = s.level + 1;
                let u = util(s.idx, s.level + 1);
                if room(s.idx, s.level + 1) && u > 0.0 {
                    heap.push(RefineStep { utility: u, idx: s.idx, level: s.level + 1 });
                }
            }
        }
    }
    levels
}

/// Baseline: classic distance LOD. Level = floor(s - log2(distance)) clamped to 0..=TILE_LEVEL, with one global offset `s`
/// chosen (bisection) as the largest that still fits `quad_budget`. Uses distance only, ignores importance and error.
/// Non-finite distance counts as infinitely far (level 0); distance below 1e-6 is clamped to 1e-6.
#[allow(dead_code)]
pub fn distance_lod_levels(patches: &[SagePatch], quad_budget: f64) -> Vec<u32> {
    let logd: Vec<f32> = patches
        .iter()
        .map(|p| if p.distance.is_finite() { p.distance.max(1e-6).log2() } else { f32::INFINITY })
        .collect();
    let at = |s: f32| -> Vec<u32> { logd.iter().map(|&ld| (s - ld).floor().clamp(0.0, TILE_LEVEL as f32) as u32).collect() };
    let (mut lo, mut hi) = (-64.0f32, 64.0f32);
    if levels_quads(&at(lo)) > quad_budget {
        return at(lo);
    }
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if levels_quads(&at(mid)) <= quad_budget { lo = mid } else { hi = mid }
    }
    at(lo)
}

#[cfg(test)]
mod refine_utility_tests {
    use super::*;

    fn inf(err: f32) -> PatchSelfInfo {
        PatchSelfInfo { geom_err: err, disp_max: 0.0, curvature: 0.0, uncertainty: 0, tile_state: 0, age_frames: 0 }
    }

    #[test]
    fn utility_has_diminishing_returns() {
        let i = inf(1.0);
        let mut last = f64::INFINITY;
        for l in 0..TILE_LEVEL as u32 {
            let u = refine_utility(&i, l, 1.0);
            assert!(u > 0.0 && u < last, "level {l}: {u} vs {last}");
            last = u;
        }
    }

    #[test]
    fn no_gain_at_or_beyond_the_tile_resolution() {
        let i = inf(1.0);
        assert_eq!(refine_gain(&i, TILE_LEVEL as u32, 1.0), 0.0);
        assert_eq!(refine_utility(&i, TILE_LEVEL as u32 + 3, 1.0), 0.0);
        assert!(refine_gain(&i, TILE_LEVEL as u32 - 1, 1.0) > 0.0);
    }

    #[test]
    fn linear_in_importance_and_error() {
        let (a, b) = (inf(1.0), inf(3.0));
        assert!((refine_gain(&a, 2, 0.5) * 2.0 - refine_gain(&a, 2, 1.0)).abs() < 1e-9);
        assert!((refine_gain(&b, 2, 1.0) - 3.0 * refine_gain(&a, 2, 1.0)).abs() < 1e-6);
        assert_eq!(level_quads(0), 1.0);
        assert_eq!(level_quads(3), 64.0);
    }

    #[test]
    fn bad_values_give_zero() {
        assert_eq!(refine_gain(&inf(f32::NAN), 1, 1.0), 0.0);
        assert_eq!(refine_gain(&inf(-1.0), 1, 1.0), 0.0);
        assert_eq!(refine_gain(&inf(1.0), 1, f32::NAN), 0.0);
        assert_eq!(refine_gain(&inf(1.0), 1, -2.0), 0.0);
    }
}

#[cfg(test)]
mod sage_allocator_tests {
    use super::*;

    fn scene(n: usize, seed: u64) -> Vec<SagePatch> {
        let mut s = seed;
        let mut r = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as f32) / (1u64 << 31) as f32
        };
        (0..n)
            .map(|_| SagePatch {
                info: PatchSelfInfo { geom_err: 0.05 + 4.0 * r() * r(), disp_max: 0.0, curvature: r(), uncertainty: 0, tile_state: 1, age_frames: 0 },
                importance: r(),
                distance: 1.0 + 60.0 * r(),
            })
            .collect()
    }

    #[test]
    fn both_stay_within_budget() {
        for seed in 1..6 {
            let p = scene(300, seed);
            for budget in [300.0, 1_000.0, 20_000.0, 500_000.0, 5e7] {
                assert!(levels_quads(&allocate_levels(&p, budget)) <= budget, "alloc seed {seed} budget {budget}");
                assert!(levels_quads(&distance_lod_levels(&p, budget)) <= budget, "dist seed {seed} budget {budget}");
            }
        }
    }

    #[test]
    fn allocator_beats_distance_baseline() {
        for seed in 1..9 {
            let p = scene(300, seed);
            for budget in [1_000.0, 20_000.0, 500_000.0, 5e6] {
                let a = weighted_error(&p, &allocate_levels(&p, budget));
                let b = weighted_error(&p, &distance_lod_levels(&p, budget));
                assert!(a <= b + 1e-9, "seed {seed} budget {budget}: alloc {a} > baseline {b}");
            }
        }
    }

    #[test]
    fn more_budget_never_increases_error() {
        for seed in 1..6 {
            let p = scene(200, seed);
            let mut last = f64::INFINITY;
            for k in 0..40 {
                let budget = 200.0 * 1.4f64.powi(k);
                let e = weighted_error(&p, &allocate_levels(&p, budget));
                assert!(e <= last + 1e-9, "seed {seed} budget {budget}: {e} > {last}");
                last = e;
            }
        }
    }

    #[test]
    fn important_patch_gets_at_least_the_level_of_an_unimportant_twin() {
        let info = PatchSelfInfo { geom_err: 1.0, disp_max: 0.0, curvature: 0.0, uncertainty: 0, tile_state: 1, age_frames: 0 };
        let twin = |importance| SagePatch { info, importance, distance: 10.0 };
        for budget in [2.0, 10.0, 40.0, 200.0, 3_000.0, 1e6] {
            let l = allocate_levels(&[twin(0.1), twin(1.0)], budget);
            assert!(l[1] >= l[0], "budget {budget}: {l:?}");
        }
    }

    #[test]
    fn edge_cases() {
        assert!(allocate_levels(&[], 100.0).is_empty());
        assert!(distance_lod_levels(&[], 100.0).is_empty());
        let p = scene(10, 3);
        assert_eq!(allocate_levels(&p, 5.0), vec![0; 10]);
        assert_eq!(distance_lod_levels(&p, 5.0), vec![0; 10]);
        let l = allocate_levels(&p, 1e12);
        assert!(l.iter().all(|&x| x <= TILE_LEVEL as u32));
        assert_eq!(allocate_levels(&p, 5_000.0), allocate_levels(&p, 5_000.0));
    }
}

#[cfg(test)]
mod effective_err_tests {
    use super::*;

    fn inf(err: f32, unc: u8, age: u16) -> PatchSelfInfo {
        PatchSelfInfo { geom_err: err, disp_max: 0.0, curvature: 0.0, uncertainty: unc, tile_state: 1, age_frames: age }
    }

    #[test]
    fn identity_when_fresh_and_exact() {
        assert_eq!(effective_geom_err(&inf(1.5, 0, 0)), 1.5);
        assert_eq!(geom_err_at_level(&inf(1.0, 0, 0), 3), 0.125);
    }

    #[test]
    fn monotone_and_bounded() {
        let (mut last_u, mut last_a) = (0.0f32, 0.0f32);
        for u in 0..=255u32 {
            let e = effective_geom_err(&inf(1.0, u as u8, 0));
            assert!(e >= last_u && e <= 1.5 + 1e-6);
            last_u = e;
        }
        for a in [0u16, 1, 10, 100, 1000, u16::MAX] {
            let e = effective_geom_err(&inf(1.0, 0, a));
            assert!(e >= last_a && e <= 1.5 + 1e-6);
            last_a = e;
        }
        let worst = effective_geom_err(&inf(1.0, 255, u16::MAX));
        assert!(worst <= 2.0 && worst > 1.99);
    }

    #[test]
    fn bad_values_give_zero() {
        assert_eq!(effective_geom_err(&inf(f32::NAN, 255, 9)), 0.0);
        assert_eq!(effective_geom_err(&inf(-1.0, 0, 0)), 0.0);
        assert_eq!(geom_err_at_level(&inf(f32::INFINITY, 0, 0), 2), 0.0);
    }

    #[test]
    fn uncertain_patch_wants_more_detail() {
        let (a, b) = (inf(1.0, 0, 0), inf(1.0, 200, 500));
        assert!(refine_gain(&b, 2, 1.0) > refine_gain(&a, 2, 1.0));
    }
}

#[cfg(test)]
mod stop_level_tests {
    use super::*;

    fn info(e: f32) -> PatchSelfInfo {
        PatchSelfInfo { geom_err: e, disp_max: 0.0, curvature: 0.0, uncertainty: 0, tile_state: 1, age_frames: 0 }
    }

    fn scene(n: usize) -> Vec<SagePatch> {
        (0..n).map(|i| SagePatch { info: info(0.1 + 0.37 * (i % 7) as f32), importance: 0.1 + 0.13 * (i % 5) as f32, distance: 1.0 + i as f32 }).collect()
    }

    #[test]
    fn monotone_bounded_and_degenerate_cases() {
        let i = info(2.0);
        let mut prev = u32::MAX;
        for m in [0.0, 0.001, 0.01, 0.1, 1.0, 10.0] {
            let l = stop_level(&i, 0.5, 0.0, 100.0, m);
            assert!(l <= prev && l <= TILE_LEVEL as u32);
            prev = l;
        }
        assert_eq!(stop_level(&info(0.0), 0.5, 0.0, 100.0, 0.0), 0);
        assert_eq!(stop_level(&i, 0.5, 1.0, 100.0, 0.0), 0);
        assert_eq!(stop_level(&i, 0.5, 0.0, 100.0, f32::NAN), stop_level(&i, 0.5, 0.0, 100.0, 0.0));
        assert_eq!(stop_level(&info(1e9), 0.9, 0.0, 1.0, 1e-6), TILE_LEVEL as u32);
    }

    #[test]
    fn full_caps_equal_floor_allocator_and_budget_holds() {
        let p = scene(120);
        let full = vec![TILE_LEVEL as u32; p.len()];
        for budget in [200.0, 5_000.0, 300_000.0] {
            assert_eq!(allocate_levels_capped(&p, budget, 0.8, 0.4, &full), allocate_levels_floor(&p, budget, 0.8, 0.4, 0.0));
            let caps: Vec<u32> = p.iter().map(|x| stop_level(&x.info, 0.8, 0.4, 50.0, 0.05)).collect();
            let a = allocate_levels_capped(&p, budget, 0.8, 0.4, &caps);
            assert!(levels_quads(&a) <= budget.max(p.len() as f64));
            assert!(a.iter().zip(&caps).all(|(l, c)| l <= c));
            assert_eq!(a, allocate_levels_capped(&p, budget, 0.8, 0.4, &caps));
        }
        assert_eq!(allocate_levels_capped(&p, 5_000.0, 0.8, 0.4, &[1, 2]), allocate_levels_floor(&p, 5_000.0, 0.8, 0.4, 0.0));
    }
}

#[cfg(test)]
mod self_info_from_patch_tests {
    use super::*;

    fn quad(s: f32) -> [Vec3; 4] {
        [Vec3::new(0.0, 0.0, 0.0) * s, Vec3::new(1.0, 0.0, 0.0) * s, Vec3::new(1.0, 1.0, 0.0) * s, Vec3::new(0.0, 1.0, 0.0) * s]
    }

    fn bent_normals(k: f32) -> [Vec3; 4] {
        // tilt each corner normal outward from the centre by k
        let c = Vec3::new(0.5, 0.5, 0.0);
        let q = quad(1.0);
        [0, 1, 2, 3].map(|i| (Vec3::Z + (q[i] - c) * k).normalize())
    }

    #[test]
    fn flat_quad_knows_it_is_flat() {
        let i = self_info_from_patch(&quad(1.0), &[Vec3::Z; 4], 0.25);
        assert!(i.geom_err < 1e-6 && i.curvature < 1e-3, "{i:?}");
        assert_eq!((i.disp_max, i.uncertainty, i.tile_state, i.age_frames), (0.25, 0, 0, 0));
    }

    #[test]
    fn bent_quad_has_more_error_and_curvature() {
        let flat = self_info_from_patch(&quad(1.0), &[Vec3::Z; 4], 0.0);
        let (a, b) = (self_info_from_patch(&quad(1.0), &bent_normals(0.3), 0.0), self_info_from_patch(&quad(1.0), &bent_normals(0.8), 0.0));
        assert!(a.geom_err > flat.geom_err && b.geom_err > a.geom_err, "{flat:?} {a:?} {b:?}");
        assert!(a.curvature > flat.curvature && b.curvature > a.curvature);
    }

    #[test]
    fn scale_invariant() {
        let n = bent_normals(0.5);
        let (a, b) = (self_info_from_patch(&quad(1.0), &n, 0.0), self_info_from_patch(&quad(37.0), &n, 0.0));
        assert!((a.geom_err - b.geom_err).abs() < 1e-4 * a.geom_err.max(1e-3), "{a:?} {b:?}");
        assert!((a.curvature - b.curvature).abs() < 1e-6);
    }

    #[test]
    fn degenerate_input_never_gives_nan() {
        let z = [Vec3::ZERO; 4];
        for (p, n) in [(z, [Vec3::ZERO; 4]), (quad(1.0), [Vec3::ZERO; 4]), (z, [Vec3::Z; 4]), (quad(f32::MAX), [Vec3::Z; 4]), ([Vec3::splat(f32::NAN); 4], [Vec3::Z; 4])] {
            let i = self_info_from_patch(&p, &n, f32::NAN);
            assert!(i.geom_err.is_finite() && i.curvature.is_finite() && i.disp_max == 0.0, "{i:?}");
        }
    }
}

/// SAGE: build the self-knowledge record of a real cage patch (corners `p`, vertex normals `n`, largest stored displacement
/// `disp_max`). `geom_err` = max `patch_geom_error` of the flat bilinear surface (blend 0) against the normal-projected one
/// (blend 1) on a 5x5 lattice: how much the normals bend the patch away from a flat quad, relative to `patch_s_cpu` (so it is
/// scale invariant). `curvature` = mean angle in radians between the normals at the four corners (cyclic order). Fresh record:
/// tile_state 0, uncertainty 0, age 0. Non-finite results become 0. Not wired.
#[allow(dead_code)]
pub fn self_info_from_patch(p: &[Vec3; 4], n: &[Vec3; 4], disp_max: f32) -> PatchSelfInfo {
    let fin = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let geom_err = patch_geom_error(p, n, 0.0, 4, &|uv| eval_pos_blend_cpu(p, n, uv, 1.0)).0;
    let mut ang = 0.0f32;
    for i in 0..4 {
        let (a, b) = (n[i].normalize_or_zero(), n[(i + 1) % 4].normalize_or_zero());
        ang += a.dot(b).clamp(-1.0, 1.0).acos();
    }
    PatchSelfInfo { geom_err: fin(geom_err), disp_max: fin(disp_max), curvature: fin(ang * 0.25), uncertainty: 0, tile_state: 0, age_frames: 0 }
}

#[cfg(test)]
mod trillion_scale_tests {
    use super::*;

    #[test]
    fn level_quads_finite_and_monotone_to_level_100() {
        let mut prev = 0.0;
        for l in 0..=100u32 {
            let q = level_quads(l);
            assert!(q.is_finite() && q >= prev);
            prev = q;
        }
    }

    #[test]
    fn trillion_patches_total_stays_finite() {
        let levels = vec![20u32; 1_000_000];
        let total = levels_quads(&levels);
        assert!(total.is_finite() && total > 1e12);
    }
}
