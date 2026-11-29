//! CPU reference of `COM_algorithm_summed_area_table` (intern/summed_area_table.cc is GPU-only;
//! semantics from the header: each texel holds the sum of all texels at or below/left of it).
#![allow(dead_code)]

pub type Float4 = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummedAreaTableOperation {
    Identity,
    Square,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub size: (i32, i32),
    pub data: Vec<Float4>,
}

impl Table {
    /// `Result::load_pixel_zero`: out of bounds reads return zero.
    pub fn load_pixel_zero(&self, p: (i32, i32)) -> Float4 {
        if p.0 < 0 || p.1 < 0 || p.0 >= self.size.0 || p.1 >= self.size.1 {
            return [0.0; 4];
        }
        self.data[(p.1 * self.size.0 + p.0) as usize]
    }
}

pub fn summed_area_table(
    input: &[Float4],
    size: (i32, i32),
    op: SummedAreaTableOperation,
) -> Table {
    let (w, h) = (size.0 as usize, size.1 as usize);
    assert_eq!(input.len(), w * h);
    let mut data = vec![[0.0f32; 4]; w * h];
    for y in 0..h {
        let mut row = [0.0f32; 4];
        for x in 0..w {
            for c in 0..4 {
                let v = input[y * w + x][c];
                row[c] += if op == SummedAreaTableOperation::Square { v * v } else { v };
                let below = if y > 0 { data[(y - 1) * w + x][c] } else { 0.0 };
                data[y * w + x][c] = row[c] + below;
            }
        }
    }
    Table { size, data }
}

/// `summed_area_table_sum`: sum of the inclusive rect [lower, upper].
pub fn summed_area_table_sum(table: &Table, lower: (i32, i32), upper: (i32, i32)) -> Float4 {
    let lo = (lower.0 - 1, lower.1 - 1);
    let up = (upper.0.min(table.size.0 - 1), upper.1.min(table.size.1 - 1));
    let a = table.load_pixel_zero(up);
    let b = table.load_pixel_zero(lo);
    let c = table.load_pixel_zero((lo.0, up.1));
    let d = table.load_pixel_zero((up.0, lo.1));
    let mut r = [0.0; 4];
    for i in 0..4 {
        r[i] = (a[i] + b[i]) - (c[i] + d[i]);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img() -> Vec<Float4> {
        (0..12).map(|i| [i as f32, 1.0, 0.0, 2.0]).collect() // 4x3
    }

    #[test]
    fn table_corner_is_total() {
        let t = summed_area_table(&img(), (4, 3), SummedAreaTableOperation::Identity);
        assert_eq!(t.load_pixel_zero((3, 2)), [66.0, 12.0, 0.0, 24.0]);
        assert_eq!(t.load_pixel_zero((0, 0)), [0.0, 1.0, 0.0, 2.0]);
        assert_eq!(t.load_pixel_zero((-1, 1)), [0.0; 4]);
    }

    #[test]
    fn rect_sum_matches_brute_force() {
        let im = img();
        let t = summed_area_table(&im, (4, 3), SummedAreaTableOperation::Identity);
        for (lo, up) in [((1, 1), (2, 2)), ((0, 0), (3, 2)), ((2, 0), (2, 0)), ((1, 0), (3, 1))] {
            let mut e = [0.0f32; 4];
            for y in lo.1..=up.1 {
                for x in lo.0..=up.0 {
                    for c in 0..4 {
                        e[c] += im[(y * 4 + x) as usize][c];
                    }
                }
            }
            assert_eq!(summed_area_table_sum(&t, lo, up), e);
        }
    }

    #[test]
    fn upper_bound_clamped_and_square_op() {
        let t = summed_area_table(&img(), (4, 3), SummedAreaTableOperation::Square);
        assert_eq!(summed_area_table_sum(&t, (0, 0), (99, 99))[0], 506.0); // sum i^2, 0..=11
        assert_eq!(summed_area_table_sum(&t, (1, 1), (1, 1))[0], 25.0);
    }
}
