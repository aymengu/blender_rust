//! Port of `COM_algorithm_morphological_distance` (intern/morphological_distance.cc), CPU path.
//! Positive distance dilates (max), negative erodes (min), circular structuring element.
#![allow(dead_code)]

pub fn morphological_distance(input: &[f32], size: (i32, i32), distance: i32) -> Vec<f32> {
    assert_eq!(input.len(), (size.0 * size.1) as usize);
    let is_dilate = distance > 0;
    let radius = distance.abs();
    let limit = if is_dilate { f32::MIN } else { f32::MAX };
    let r2 = radius * radius;
    let mut out = Vec::with_capacity(input.len());
    for ty in 0..size.1 {
        for tx in 0..size.0 {
            let (sx, sy) = ((tx - radius).max(0) - tx, (ty - radius).max(0) - ty);
            let (ex, ey) = ((tx + radius + 1).min(size.0) - tx, (ty + radius + 1).min(size.1) - ty);
            let mut value = limit;
            for y in sy..ey {
                let yy = y * y;
                for x in sx..ex {
                    if x * x + yy > r2 {
                        continue;
                    }
                    let v = input[((ty + y) * size.0 + tx + x) as usize];
                    value = if is_dilate { value.max(v) } else { value.min(v) };
                }
            }
            out.push(value);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(w: i32, h: i32, p: (i32, i32)) -> Vec<f32> {
        (0..h).flat_map(|y| (0..w).map(move |x| if (x, y) == p { 1.0 } else { 0.0 })).collect()
    }

    #[test]
    fn dilate_radius_one_is_plus_shape() {
        let o = morphological_distance(&single(5, 5, (2, 2)), (5, 5), 1);
        let on: Vec<_> = (0..25).filter(|&i| o[i] == 1.0).collect();
        assert_eq!(on, vec![7, 11, 12, 13, 17]);
    }

    #[test]
    fn dilate_radius_two_is_round() {
        let o = morphological_distance(&single(7, 7, (3, 3)), (7, 7), 2);
        assert_eq!(o.iter().filter(|&&v| v == 1.0).count(), 13);
        assert_eq!(o[1 * 7 + 1], 0.0); // corner of the 5x5 window is outside the circle
        assert_eq!(o[1 * 7 + 3], 1.0);
    }

    #[test]
    fn erode_shrinks_and_clips_at_borders() {
        let ones = vec![1.0f32; 25];
        let o = morphological_distance(&ones, (5, 5), -1);
        assert!(o.iter().all(|&v| v == 1.0)); // out of bounds pixels are skipped
        let mut img = ones.clone();
        img[12] = 0.0;
        let e = morphological_distance(&img, (5, 5), -1);
        let off: Vec<_> = (0..25).filter(|&i| e[i] == 0.0).collect();
        assert_eq!(off, vec![7, 11, 12, 13, 17]);
    }
}
