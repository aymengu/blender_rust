//! Port of `COM_algorithm_jump_flooding` (header + intern/jump_flooding.cc), CPU path (1+JFA).
#![allow(dead_code)]

pub type Int2 = (i32, i32);

/// `JUMP_FLOODING_NON_FLOODED_VALUE`.
pub const NON_FLOODED: Int2 = (-1, -1);

pub fn encode_jump_flooding_value(closest_seed: Int2, is_flooded: bool) -> Int2 {
    if is_flooded { closest_seed } else { NON_FLOODED }
}

pub fn initialize_jump_flooding_value(texel: Int2, is_seed: bool) -> Int2 {
    encode_jump_flooding_value(texel, is_seed)
}

fn dist_sq(a: Int2, b: Int2) -> f32 {
    let (dx, dy) = ((a.0 - b.0) as f32, (a.1 - b.1) as f32);
    dx * dx + dy * dy
}

/// One pass of `jump_flooding_pass_cpu`.
fn pass(input: &[Int2], size: Int2, step: i32) -> Vec<Int2> {
    let mut out = Vec::with_capacity(input.len());
    for y in 0..size.1 {
        for x in 0..size.0 {
            let mut best = (0, 0);
            let mut min_d = f32::MAX;
            for j in -1..=1 {
                for i in -1..=1 {
                    let (nx, ny) = (x + i * step, y + j * step);
                    if nx < 0 || ny < 0 || nx >= size.0 || ny >= size.1 {
                        continue;
                    }
                    let v = input[(ny * size.0 + nx) as usize];
                    if v == NON_FLOODED {
                        continue;
                    }
                    let d = dist_sq(v, (x, y));
                    if d < min_d {
                        min_d = d;
                        best = v;
                    }
                }
            }
            out.push(encode_jump_flooding_value(best, min_d != f32::MAX));
        }
    }
    out
}

/// `jump_flooding`: `input` holds values from `initialize_jump_flooding_value`.
pub fn jump_flooding(input: &[Int2], size: Int2) -> Vec<Int2> {
    assert_eq!(input.len(), (size.0 * size.1) as usize);
    let mut cur = pass(input, size, 1);
    let max_size = size.0.max(size.1).max(1);
    let mut step = (max_size as u32).next_power_of_two() as i32 / 2;
    while step != 0 {
        cur = pass(&cur, size, step);
        step /= 2;
    }
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init(size: Int2, seeds: &[Int2]) -> Vec<Int2> {
        let mut v = Vec::new();
        for y in 0..size.1 {
            for x in 0..size.0 {
                v.push(initialize_jump_flooding_value((x, y), seeds.contains(&(x, y))));
            }
        }
        v
    }

    #[test]
    fn encode_helpers() {
        assert_eq!(encode_jump_flooding_value((3, 4), true), (3, 4));
        assert_eq!(encode_jump_flooding_value((3, 4), false), NON_FLOODED);
        assert_eq!(initialize_jump_flooding_value((2, 2), false), NON_FLOODED);
    }

    #[test]
    fn single_seed_floods_everything() {
        let size = (7, 5);
        let out = jump_flooding(&init(size, &[(2, 3)]), size);
        assert!(out.iter().all(|&v| v == (2, 3)));
    }

    #[test]
    fn two_seeds_match_brute_force_distance() {
        let size = (9, 6);
        let seeds = [(1, 1), (7, 4)];
        let out = jump_flooding(&init(size, &seeds), size);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let got = out[(y * size.0 + x) as usize];
                assert!(seeds.contains(&got));
                let best = seeds.iter().map(|&s| dist_sq(s, (x, y))).fold(f32::MAX, f32::min);
                assert_eq!(dist_sq(got, (x, y)), best);
            }
        }
    }

    #[test]
    fn no_seeds_stays_non_flooded() {
        let size = (4, 4);
        assert!(jump_flooding(&init(size, &[]), size).iter().all(|&v| v == NON_FLOODED));
    }
}
