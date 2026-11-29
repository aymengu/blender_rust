//! 500M-triangle stress test of the Infinimesh frame planner (CPU model, no GPU needed).
//!
//! The scene is a 250x250 grid of quad patches at subdivision level 6: 62,500 * 4^6 * 2 = 512M nominal triangles.
//! Nothing that large is stored. Each frame the planner culls patches against the view frustum (`frustum_planes`), picks a
//! per-patch level from its screen-space edge length and the LOD scale (same rule as `lv_of`: ceil(log2(edge_px / scale))),
//! and feeds the drawn quad count to the quad-budget controller `next_lod_scale`. The tests prove the 512M scene settles
//! inside the 1M-quad draw budget from every camera, stays there, and that one frame of planning is cheap.
#![cfg(test)]

use glam::{Mat4, Vec3, Vec4};

use super::adaptive_lod::next_lod_scale;
use super::culling::frustum_planes;
use super::patch::{FOV_Y, QUAD_BUDGET};
use super::stats::{format_count, nominal_tris};

const GRID: u32 = 250;
const LEVEL: u32 = 6;
const PATCH_SIZE: f32 = 1.0;
const VIEW_W: f32 = 1920.0;
const VIEW_H: f32 = 1080.0;

struct Frame {
    drawn_quads: f64,
    visible_patches: u32,
}

/// Plans one frame: frustum cull, then the finest level whose edge is >= 1 px after LOD scaling, capped at LEVEL.
fn plan_frame(eye: Vec3, target: Vec3, scale: f32) -> Frame {
    let proj = Mat4::perspective_rh(FOV_Y, VIEW_W / VIEW_H, 0.01, 1e4);
    let view = Mat4::look_at_rh(eye, target, Vec3::Z);
    let planes = frustum_planes(&(proj * view));
    let focal_px = VIEW_H * 0.5 / (FOV_Y * 0.5).tan();
    let radius = PATCH_SIZE * std::f32::consts::FRAC_1_SQRT_2;
    let half = GRID as f32 * PATCH_SIZE * 0.5;
    let (mut drawn, mut visible) = (0.0f64, 0u32);
    for y in 0..GRID {
        for x in 0..GRID {
            let c = Vec3::new((x as f32 + 0.5) * PATCH_SIZE - half, (y as f32 + 0.5) * PATCH_SIZE - half, 0.0);
            let p = Vec4::new(c.x, c.y, c.z, 1.0);
            if planes.iter().any(|pl| pl.dot(p) < -radius) {
                continue;
            }
            visible += 1;
            let dist = (c - eye).length().max(1e-3);
            let edge_px = PATCH_SIZE * focal_px / dist;
            let want = (edge_px / scale).max(1.0).log2().ceil() as u32;
            drawn += (1u64 << (2 * want.min(LEVEL))) as f64;
        }
    }
    Frame { drawn_quads: drawn, visible_patches: visible }
}

/// Runs the budget loop until the drawn quads stop changing the scale; returns (frames used, final frame).
fn settle(eye: Vec3, target: Vec3) -> (usize, Frame) {
    let mut scale = 1.0f32;
    for frame in 1..=60 {
        let f = plan_frame(eye, target, scale);
        let next = next_lod_scale(scale, f.drawn_quads);
        if next == scale {
            return (frame, f);
        }
        scale = next;
    }
    panic!("budget controller did not settle within 60 frames");
}

fn cameras() -> [(Vec3, Vec3); 4] {
    [
        (Vec3::new(0.0, -180.0, 120.0), Vec3::ZERO), // whole grid in view
        (Vec3::new(0.0, -20.0, 6.0), Vec3::ZERO),    // close, grazing
        (Vec3::new(0.0, 0.0, 400.0), Vec3::new(0.0, 0.1, 0.0)), // top view, far
        (Vec3::new(10.0, 10.0, 1.5), Vec3::new(40.0, 40.0, 0.0)), // ground level
    ]
}

#[test]
fn scene_is_over_500_million_triangles() {
    let tris = nominal_tris((GRID * GRID) as u64, LEVEL);
    assert!(tris >= 500_000_000, "only {}", format_count(tris));
    assert_eq!(format_count(tris), "512.0M");
}

#[test]
fn every_camera_settles_inside_the_quad_budget() {
    let nominal_quads = (GRID * GRID) as f64 * (1u64 << (2 * LEVEL)) as f64;
    for (eye, target) in cameras() {
        let (frames, f) = settle(eye, target);
        eprintln!("camera {eye}: {} visible patches, {} quads drawn, {frames} frames", f.visible_patches, f.drawn_quads);
        assert!(f.visible_patches > 0, "camera {eye} sees nothing");
        assert!(f.drawn_quads <= QUAD_BUDGET, "camera {eye} draws {} quads, over budget", f.drawn_quads);
        assert!(nominal_quads / f.drawn_quads >= 250.0, "camera {eye}: reduction only {:.0}x", nominal_quads / f.drawn_quads);
        assert!(frames <= 40, "camera {eye} needed {frames} frames");
    }
}

#[test]
fn settled_scale_holds_steady_frame_to_frame() {
    for (eye, target) in cameras() {
        let mut scale = 1.0f32;
        for _ in 0..60 {
            scale = next_lod_scale(scale, plan_frame(eye, target, scale).drawn_quads);
        }
        let before = scale;
        for _ in 0..10 {
            scale = next_lod_scale(scale, plan_frame(eye, target, scale).drawn_quads);
        }
        assert_eq!(scale, before, "camera {eye} oscillates");
    }
}

#[test]
fn far_patches_get_coarser_levels_than_near_ones() {
    let eye = Vec3::new(0.0, -20.0, 6.0);
    let near = plan_frame(eye, Vec3::new(0.0, -10.0, 0.0), 1.0);
    let far = plan_frame(Vec3::new(0.0, -2000.0, 600.0), Vec3::ZERO, 1.0);
    assert!(far.visible_patches >= near.visible_patches);
    assert!(far.drawn_quads / (far.visible_patches as f64) < near.drawn_quads / (near.visible_patches as f64));
}

#[test]
fn one_frame_of_planning_for_512m_triangles_is_fast() {
    let (eye, target) = cameras()[0];
    let t = std::time::Instant::now();
    let runs = 20;
    for i in 0..runs {
        std::hint::black_box(plan_frame(eye, target, 1.0 + i as f32 * 0.01));
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / runs as f64;
    // Generous bound so slow CI machines pass; ~1 ms on a desktop core with opt-level 3.
    assert!(ms < 50.0, "planning took {ms:.2} ms per frame");
}
