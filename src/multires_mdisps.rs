//! Multires displacement grids (`MDisps`), the per-corner data layer of the Multires modifier.
//!
//! Modelled on Blender:
//!  - `struct MDisps` (makesdna/DNA_meshdata_types.h:223): `totdisp` and the `disps` vectors of one corner
//!  - `multires_grid_tot[]` / `multires_side_tot[]` (blenkernel/intern/multires.cc:50)
//!  - `multires_set_tot_mdisps()` (multires.cc:410): every corner's `totdisp` follows the level
//!  - `multires_copy_grid()` (multires.cc:427): copy between grids of different size by skipping
//!  - `multires_mdisp_corners()` (multires.cc:694) and `get_levels_from_disps()` (multires.cc:352)

/// `multires_grid_tot[]`: points in one corner grid per level.
pub const GRID_TOT: [usize; 14] = [0, 4, 9, 25, 81, 289, 1089, 4225, 16641, 66049, 263169, 1050625, 4198401, 16785409];
/// `multires_side_tot[]`: points along one side of a corner grid per level.
pub const SIDE_TOT: [usize; 14] = [0, 2, 3, 5, 9, 17, 33, 65, 129, 257, 513, 1025, 2049, 4097];

/// Displacements of one face corner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MDisps {
    pub totdisp: usize,
    pub disps: Vec<[f32; 3]>,
}

impl MDisps {
    /// A zeroed grid for `lvl` (`0..=13`).
    pub fn new(lvl: usize) -> Self {
        let n = GRID_TOT[lvl.min(13)];
        MDisps { totdisp: n, disps: vec![[0.0; 3]; n] }
    }

    /// Level whose grid holds `totdisp` points, as `get_levels_from_disps()` finds it; 0 when empty or unmatched.
    pub fn level(&self) -> usize {
        GRID_TOT.iter().position(|&t| t == self.totdisp && t > 0).unwrap_or(0)
    }

    /// `multires_mdisp_corners()`: how many corner grids `totdisp` spans (a loose grid is 1, an n-gon n).
    pub fn corners(&self) -> usize {
        for lvl in (1..=13).rev() {
            let side = (1usize << (lvl - 1)) + 1;
            if self.totdisp % (side * side) == 0 {
                return self.totdisp / (side * side);
            }
        }
        0
    }

    /// `multires_copy_grid(gridA = self, gridB = other)`: copies between grids of `size_a` and `size_b` points
    /// per side. Higher resolution into lower keeps every `skip`-th point; the reverse scatters onto the
    /// coarse lattice and leaves the rest untouched.
    pub fn copy_grid(&mut self, other: &MDisps, size_a: usize, size_b: usize) {
        if size_a > size_b {
            let skip = (size_a - 1) / (size_b - 1);
            for y in 0..size_b {
                for x in 0..size_b {
                    self.disps[y * skip * size_a + x * skip] = other.disps[y * size_b + x];
                }
            }
        } else {
            let skip = (size_b - 1) / (size_a - 1);
            for y in 0..size_a {
                for x in 0..size_a {
                    self.disps[y * size_a + x] = other.disps[y * skip * size_b + x * skip];
                }
            }
        }
    }
}

/// `multires_set_tot_mdisps()`: sets `totdisp` of every corner to the grid size of `lvl`.
pub fn set_tot_mdisps(layer: &mut [MDisps], lvl: usize) {
    for m in layer {
        m.totdisp = GRID_TOT[lvl.min(13)];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_square_of_side() {
        for l in 1..14 {
            assert_eq!(SIDE_TOT[l] * SIDE_TOT[l], GRID_TOT[l]);
            assert_eq!(SIDE_TOT[l], (1 << (l - 1)) + 1);
        }
    }

    #[test]
    fn level_and_corners() {
        assert_eq!(MDisps::new(3).level(), 3);
        assert_eq!(MDisps::default().level(), 0);
        assert_eq!(MDisps::new(2).corners(), 1);
        let tri = MDisps { totdisp: 3 * GRID_TOT[2], disps: vec![] };
        assert_eq!(tri.corners(), 3);
    }

    #[test]
    fn set_tot_follows_level() {
        let mut l = vec![MDisps::new(1), MDisps::new(1)];
        set_tot_mdisps(&mut l, 4);
        assert!(l.iter().all(|m| m.totdisp == 81));
    }

    #[test]
    fn copy_grid_down_and_up() {
        let mut hi = MDisps::new(3); // 5x5
        for (i, d) in hi.disps.iter_mut().enumerate() {
            *d = [i as f32, 0.0, 0.0];
        }
        let mut lo = MDisps::new(2); // 3x3
        lo.copy_grid(&hi, 3, 5);
        assert_eq!(lo.disps[0][0], 0.0);
        assert_eq!(lo.disps[1][0], 2.0);
        assert_eq!(lo.disps[3][0], 10.0);
        assert_eq!(lo.disps[8][0], 24.0);
        let mut up = MDisps::new(3);
        up.copy_grid(&lo, 5, 3);
        assert_eq!(up.disps[2][0], 2.0);
        assert_eq!(up.disps[10][0], 10.0);
        assert_eq!(up.disps[1][0], 0.0);
    }
}
