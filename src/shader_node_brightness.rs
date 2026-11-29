//! Brightness/Contrast shader node (`node_shader_brightness.cc`, GPU `gpu_shader_material_bright_contrast.bsl.hh`):
//! `a = 1 + contrast; b = bright - contrast * 0.5; rgb = max(a * rgb + b, 0)`, alpha unchanged.
//! Sockets: Color default white, Bright and Contrast default 0, range -100..100.

pub const BRIGHT_DEFAULT: f32 = 0.0;
pub const CONTRAST_DEFAULT: f32 = 0.0;
pub const SOCKET_MIN: f32 = -100.0;
pub const SOCKET_MAX: f32 = 100.0;

/// The Color output for an RGBA input.
pub fn brightness_contrast(color: [f32; 4], bright: f32, contrast: f32) -> [f32; 4] {
    let a = 1.0 + contrast;
    let b = bright - contrast * 0.5;
    [(a * color[0] + b).max(0.0), (a * color[1] + b).max(0.0), (a * color[2] + b).max(0.0), color[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_identity() {
        let c = [0.25, 0.5, 1.0, 0.3];
        assert_eq!(brightness_contrast(c, BRIGHT_DEFAULT, CONTRAST_DEFAULT), c);
    }

    #[test]
    fn brightness_adds_and_contrast_scales_around_half() {
        assert_eq!(brightness_contrast([0.5, 0.5, 0.5, 1.0], 0.25, 0.0), [0.75, 0.75, 0.75, 1.0]);
        // contrast 1: a=2, b=-0.5 -> 0.5 stays 0.5, 0.75 -> 1.0
        assert_eq!(brightness_contrast([0.5, 0.75, 0.0, 0.2], 0.0, 1.0), [0.5, 1.0, 0.0, 0.2]);
    }

    #[test]
    fn negative_results_clamp_to_zero() {
        assert_eq!(brightness_contrast([0.1, 0.0, 0.2, 0.5], -1.0, 0.0), [0.0, 0.0, 0.0, 0.5]);
    }
}
