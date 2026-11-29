//! Port of `COM_algorithm_pad` (intern/pad.cc), CPU path. Generic over texel type.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaddingMethod {
    Zero,
    Extend,
}

/// `Result::load_pixel_zero` / `load_pixel_extended` for a row-major image.
fn load<T: Copy + Default>(input: &[T], w: i32, h: i32, p: (i32, i32), m: PaddingMethod) -> T {
    match m {
        PaddingMethod::Zero => {
            if p.0 < 0 || p.1 < 0 || p.0 >= w || p.1 >= h {
                T::default()
            } else {
                input[(p.1 * w + p.0) as usize]
            }
        }
        PaddingMethod::Extend => {
            let x = p.0.clamp(0, w - 1);
            let y = p.1.clamp(0, h - 1);
            input[(y * w + x) as usize]
        }
    }
}

/// Pads `input` (w x h) by `size` texels on every side; returns (data, (w + 2sx, h + 2sy)).
pub fn pad<T: Copy + Default>(
    input: &[T],
    w: i32,
    h: i32,
    size: (i32, i32),
    method: PaddingMethod,
) -> (Vec<T>, (i32, i32)) {
    assert_eq!(input.len(), (w * h) as usize);
    let (ow, oh) = (w + size.0 * 2, h + size.1 * 2);
    let mut out = Vec::with_capacity((ow * oh) as usize);
    for y in 0..oh {
        for x in 0..ow {
            out.push(load(input, w, h, (x - size.0, y - size.1), method));
        }
    }
    (out, (ow, oh))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_pad_asymmetric_size() {
        let (o, sz) = pad(&[1.0f32, 2.0, 3.0, 4.0], 2, 2, (1, 2), PaddingMethod::Zero);
        assert_eq!(sz, (4, 6));
        assert_eq!(o.len(), 24);
        assert_eq!(&o[8..12], &[0.0, 1.0, 2.0, 0.0]); // first input row at y = 2
        assert_eq!(&o[12..16], &[0.0, 3.0, 4.0, 0.0]);
        assert_eq!(o.iter().sum::<f32>(), 10.0);
    }

    #[test]
    fn extend_pad_clamps_to_edge() {
        let (o, sz) = pad(&[1.0f32, 2.0, 3.0, 4.0], 2, 2, (1, 1), PaddingMethod::Extend);
        assert_eq!(sz, (4, 4));
        assert_eq!(&o[0..4], &[1.0, 1.0, 2.0, 2.0]);
        assert_eq!(&o[4..8], &[1.0, 1.0, 2.0, 2.0]);
        assert_eq!(&o[12..16], &[3.0, 3.0, 4.0, 4.0]);
    }

    #[test]
    fn float4_zero_pad_and_zero_size_identity() {
        let img = [[1.0f32, 2.0, 3.0, 4.0]];
        let (o, sz) = pad(&img, 1, 1, (1, 0), PaddingMethod::Zero);
        assert_eq!((sz, o[1]), ((3, 1), [1.0, 2.0, 3.0, 4.0]));
        assert_eq!(o[0], [0.0; 4]);
        let (same, s2) = pad(&img, 1, 1, (0, 0), PaddingMethod::Extend);
        assert_eq!((same, s2), (img.to_vec(), (1, 1)));
    }
}
