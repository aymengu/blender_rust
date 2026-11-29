//! GPU entry for the 3D region with the signature idea of `workbench::draw_scene` (`draw_manager.cc` role): draws the
//! scene with the solid pass, blits the pixels into the softbuffer at the region and returns the id and depth buffers.
//! `None` on any failure so that the CPU path draws instead.

use super::context::GpuContext;
use super::scene_data;
use super::solid_pass::SolidPass;
use super::solid_shader::SolidUniforms;
use crate::area::Rcti;
use crate::scene::Scene;
use crate::view3d::{Mat4, RegionView3D};
use crate::workbench::SceneRender;

pub struct GpuViewport {
    gpu: GpuContext,
    pass: SolidPass,
}

/// `persmat` (OpenGL clip z in -w..w) as a wgpu matrix (z in 0..w): row 2 becomes (row 2 + row 3) / 2. Column major,
/// like `persmat` and `Mat4::from_cols_array_2d`.
pub fn view_proj(persmat: &Mat4) -> [[f32; 4]; 4] {
    let mut m = *persmat;
    for c in 0..4 {
        m[c][2] = 0.5 * (persmat[c][2] + persmat[c][3]);
    }
    m
}

/// Copies `pixels` (`rw * rh`, top row first) into `buf` (`width * height`, top row first) with the region's bottom
/// left corner at `region.xmin/ymin` counted from the bottom of the buffer; anything outside the buffer is clipped.
pub fn blit(buf: &mut [u32], width: usize, height: usize, region: &Rcti, pixels: &[u32], rw: usize, rh: usize) {
    if pixels.len() < rw * rh || buf.len() < width * height {
        return;
    }
    let (x0, x1) = (region.xmin.max(0) as usize, ((region.xmin + rw as i32).max(0) as usize).min(width));
    if x0 >= x1 {
        return;
    }
    let skip = x0 as i32 - region.xmin;
    for gy in 0..rh {
        let by = region.ymin + (rh - 1 - gy) as i32;
        if by < 0 || by as usize >= height {
            continue;
        }
        let (row, src) = ((height - 1 - by as usize) * width, gy * rw + skip as usize);
        buf[row + x0..row + x1].copy_from_slice(&pixels[src..src + (x1 - x0)]);
    }
}

/// Whether the GPU path draws: `BLENDER_RS_CPU=1` forces the CPU path, otherwise the GPU draws when one exists.
pub fn use_gpu(env_cpu: Option<&str>, has_gpu: bool) -> bool {
    has_gpu && env_cpu != Some("1")
}

impl GpuViewport {
    /// `None` without a usable GPU.
    pub fn new() -> Option<GpuViewport> {
        let gpu = GpuContext::new_headless()?;
        let pass = SolidPass::new(&gpu);
        Some(GpuViewport { gpu, pass })
    }

    pub fn draw_scene(&self, buf: &mut [u32], width: usize, height: usize, region: Rcti, rv3d: &RegionView3D, scene: &Scene, background: [f64; 3]) -> Option<SceneRender> {
        let (rw, rh) = (region.size_x() + 1, region.size_y() + 1);
        if rw <= 0 || rh <= 0 {
            return None;
        }
        let v = &rv3d.viewmat;
        let u = SolidUniforms { view_proj: view_proj(&rv3d.persmat), light_dir: [v[0][2], v[1][2], v[2][2], 0.0], color: [0.8, 0.8, 0.8, 1.0] };
        let f = self.pass.render_cached(&self.gpu, scene_data::signature(scene), || scene_data::build(scene), &u, rw as u32, rh as u32, background)?;
        blit(buf, width, height, &region, &f.pixels, rw as usize, rh as usize);
        Some(SceneRender { depth: f.depth, ids: f.ids })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_z_row_maps_gl_clip_to_wgpu_clip() {
        let mut p = [[0.0f32; 4]; 4];
        p[2][2] = -1.0; // z' = -z ... row 2 col 2
        p[3][2] = -0.2;
        p[2][3] = -1.0;
        let m = view_proj(&p);
        assert_eq!((m[2][2], m[3][2], m[2][3]), (0.5 * (-1.0 + -1.0), 0.5 * (-0.2 + 0.0), -1.0));
        assert_eq!(m[0], p[0], "other rows untouched");
    }

    #[test]
    fn use_gpu_truth_table() {
        assert!(use_gpu(None, true));
        assert!(use_gpu(Some("0"), true));
        assert!(!use_gpu(Some("1"), true));
        assert!(!use_gpu(None, false));
        assert!(!use_gpu(Some("1"), false));
    }

    #[test]
    fn blit_places_the_region_and_clips() {
        let mut buf = vec![0u32; 4 * 4];
        let region = Rcti { xmin: 1, xmax: 2, ymin: 0, ymax: 1 };
        blit(&mut buf, 4, 4, &region, &[1, 2, 3, 4], 2, 2);
        assert_eq!(&buf[8..12], &[0, 1, 2, 0], "top row of the region");
        assert_eq!(&buf[12..16], &[0, 3, 4, 0], "bottom row of the buffer");
        let mut clipped = vec![0u32; 4];
        blit(&mut clipped, 2, 2, &Rcti { xmin: 1, xmax: 2, ymin: -1, ymax: 0 }, &[1, 2, 3, 4], 2, 2);
        assert_eq!(clipped, vec![0, 0, 0, 1], "the region top row is the lowest visible one");
    }

    #[test]
    fn an_empty_region_gives_none() {
        let Some(v) = GpuViewport::new() else { return };
        let s = Scene::startup();
        let rv = RegionView3D::default();
        let mut buf = vec![0u32; 16];
        assert!(v.draw_scene(&mut buf, 4, 4, Rcti { xmin: 0, xmax: -1, ymin: 0, ymax: 3 }, &rv, &s, [0.0; 3]).is_none());
    }
}
