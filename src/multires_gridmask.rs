//! Per-corner grid paint mask (`GridPaintMask`, `CD_GRID_PAINT_MASK`): one float per grid point of a corner grid.
//!
//! Modelled on Blender:
//!  - `BKE_paint_grid_paint_mask()` (blenkernel/intern/paint.cc:1973): sample at a lower level by striding
//!  - `multires_grid_paint_mask_downsample()` (blenkernel/intern/multires.cc:450): re-store at a lower level
//!  - `CCG_grid_size` / `CCG_grid_factor`: side `(1 << (level - 1)) + 1`, stride `1 << (total - level)`
//!
//! Upsampling (Subdivide) is not in Blender's mask code; it uses the linear rule of `upsample_grid`.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridMask {
    pub level: usize,
    pub data: Vec<f32>,
}

fn side(level: usize) -> usize {
    (1usize << (level - 1)) + 1
}

impl GridMask {
    /// A zeroed mask for `level` (>= 1).
    pub fn new(level: usize) -> GridMask {
        GridMask { level, data: vec![0.0; side(level) * side(level)] }
    }

    /// `BKE_paint_grid_paint_mask()`: the value at point (x, y) of a grid of `level <= self.level`.
    pub fn sample(&self, level: usize, x: usize, y: usize) -> f32 {
        let factor = 1usize << (self.level - level);
        self.data[(y * factor) * side(self.level) + x * factor]
    }

    /// `multires_grid_paint_mask_downsample()`: only acts when `level < self.level`.
    pub fn downsample(&mut self, level: usize) {
        if level >= self.level {
            return;
        }
        let n = side(level);
        let data = (0..n * n).map(|i| self.sample(level, i % n, i / n)).collect();
        *self = GridMask { level, data };
    }

    /// One level up: old points keep the even lattice, new points are the linear mean of their neighbours.
    pub fn upsample(&self) -> GridMask {
        let (s, t) = (side(self.level), side(self.level + 1));
        let at = |x: usize, y: usize| self.data[y * s + x];
        let mut out = GridMask::new(self.level + 1);
        for y in 0..t {
            for x in 0..t {
                let (x0, y0, x1, y1) = (x / 2, y / 2, (x + 1) / 2, (y + 1) / 2);
                out.data[y * t + x] = 0.25 * (at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsample_strides_like_blender() {
        let mut m = GridMask::new(3);
        for (i, v) in m.data.iter_mut().enumerate() {
            *v = i as f32;
        }
        assert_eq!(m.sample(2, 1, 1), m.data[2 * 5 + 2]);
        let before = m.clone();
        m.downsample(2);
        assert_eq!((m.level, m.data.len()), (2, 9));
        assert_eq!(m.data[4], before.data[2 * 5 + 2]);
        m.downsample(3);
        assert_eq!(m.level, 2, "no-op above current level");
    }

    #[test]
    fn upsample_keeps_lattice_points_and_a_flat_mask() {
        let mut m = GridMask::new(1);
        m.data = vec![1.0, 0.0, 0.0, 1.0];
        let u = m.upsample();
        assert_eq!((u.level, u.data.len()), (2, 9));
        assert_eq!((u.data[0], u.data[2], u.data[6], u.data[8]), (1.0, 0.0, 0.0, 1.0));
        let mut f = GridMask::new(2);
        f.data.fill(1.0);
        assert!(f.upsample().data.iter().all(|&v| v == 1.0));
    }
}
