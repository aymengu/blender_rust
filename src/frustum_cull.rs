//! Object bounding box vs view frustum test, ported from `View::frustum_culling_planes_calc`
//! (`draw/intern/draw_view.cc`, planes from `planes_from_projmat`) and the sphere/box test that
//! `draw_sculpt.cc` uses through `node_frustum_contain_aabb`. Pure math, no GPU.

type Mat4 = [[f32; 4]; 4];

/// Frustum planes `[a, b, c, d]` (inside when `a*x + b*y + c*z + d >= 0`), normalized, in the order
/// left, right, bottom, top, near, far. `persmat` uses the same layout as `View3D::persmat`.
pub fn planes_from_persmat(p: &Mat4) -> [[f32; 4]; 6] {
    let mut out = [[0.0f32; 4]; 6];
    for (i, (axis, sign)) in [(0, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)].into_iter().enumerate() {
        for c in 0..4 {
            out[i][c] = p[c][3] + sign * p[c][axis];
        }
        let len = (out[i][0] * out[i][0] + out[i][1] * out[i][1] + out[i][2] * out[i][2]).sqrt();
        if len != 0.0 {
            for c in 0..4 {
                out[i][c] /= len;
            }
        }
    }
    out
}

/// False only when all 8 corners of `bbox` (`[min, max]`) lie outside one frustum plane.
/// Conservative: a box that straddles a plane or encloses the frustum is kept.
pub fn bbox_in_frustum(bbox: [[f32; 3]; 2], persmat: &Mat4) -> bool {
    let planes = planes_from_persmat(persmat);
    planes.iter().all(|pl| {
        (0..8).any(|k| {
            let x = bbox[k & 1][0];
            let y = bbox[(k >> 1) & 1][1];
            let z = bbox[(k >> 2) & 1][2];
            pl[0] * x + pl[1] * y + pl[2] * z + pl[3] >= 0.0
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenGL perspective (fov 90, aspect 1, near 1, far 100) looking down -Z from the origin,
    /// in the `persmat[col][row]` layout.
    fn persp() -> Mat4 {
        let (n, f) = (1.0f32, 100.0f32);
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, -(f + n) / (f - n), -1.0],
            [0.0, 0.0, -2.0 * f * n / (f - n), 0.0],
        ]
    }

    fn cube(c: [f32; 3], h: f32) -> [[f32; 3]; 2] {
        [[c[0] - h, c[1] - h, c[2] - h], [c[0] + h, c[1] + h, c[2] + h]]
    }

    #[test]
    fn inside() {
        assert!(bbox_in_frustum(cube([0.0, 0.0, -10.0], 1.0), &persp()));
    }

    #[test]
    fn outside_side_and_far() {
        assert!(!bbox_in_frustum(cube([50.0, 0.0, -10.0], 1.0), &persp()));
        assert!(!bbox_in_frustum(cube([0.0, 0.0, -500.0], 1.0), &persp()));
    }

    #[test]
    fn straddling_kept() {
        assert!(bbox_in_frustum(cube([10.0, 0.0, -10.0], 2.0), &persp()));
        assert!(bbox_in_frustum(cube([0.0, 0.0, -100.0], 5.0), &persp()));
    }

    #[test]
    fn behind_camera_culled() {
        assert!(!bbox_in_frustum(cube([0.0, 0.0, 10.0], 1.0), &persp()));
    }

    #[test]
    fn huge_box_enclosing_frustum_kept() {
        assert!(bbox_in_frustum(cube([0.0, 0.0, 0.0], 1000.0), &persp()));
    }
}
