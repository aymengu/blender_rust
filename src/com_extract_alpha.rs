//! Port of `COM_algorithm_extract_alpha` (intern/extract_alpha.cc), CPU path.
#![allow(dead_code)]

/// Writes the alpha channel of every color texel to a float image.
pub fn extract_alpha(input: &[[f32; 4]]) -> Vec<f32> {
    input.iter().map(|c| c[3]).collect()
}

/// Single-value variant: the alpha of the single color.
pub fn extract_alpha_single(color: [f32; 4]) -> f32 {
    color[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_alpha_per_texel() {
        let img = [[1.0, 0.5, 0.25, 0.75], [0.0, 0.0, 0.0, 0.0], [9.0, 8.0, 7.0, 1.0]];
        assert_eq!(extract_alpha(&img), vec![0.75, 0.0, 1.0]);
    }

    #[test]
    fn empty_and_single_value() {
        assert!(extract_alpha(&[]).is_empty());
        assert_eq!(extract_alpha_single([0.1, 0.2, 0.3, 0.4]), 0.4);
    }
}
