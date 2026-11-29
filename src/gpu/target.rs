//! Offscreen GPU viewport target: row padding for texture-to-buffer copies (wgpu needs
//! `COPY_BYTES_PER_ROW_ALIGNMENT` = 256) and the way back to tightly packed rows (`gpu_framebuffer.cc` readback role).

pub const ROW_ALIGN: u32 = 256;
pub const BYTES_PER_PIXEL: u32 = 4;

/// Bytes per row of a `width` pixel row, rounded up to `ROW_ALIGN`. 0 for width 0.
pub fn padded_bytes_per_row(width: u32) -> u32 {
    (width * BYTES_PER_PIXEL).div_ceil(ROW_ALIGN) * ROW_ALIGN
}

/// Size of the readback buffer for a `width` x `height` target.
pub fn buffer_size(width: u32, height: u32) -> u64 {
    padded_bytes_per_row(width) as u64 * height as u64
}

/// Drops the padding of every row of `padded` (as read back) and returns `width * height * 4` tight bytes. Empty for
/// a zero size or a buffer that is too short.
pub fn unpad_rows(padded: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (row, stride) = ((width * BYTES_PER_PIXEL) as usize, padded_bytes_per_row(width) as usize);
    if row == 0 || height == 0 || padded.len() < stride * (height as usize - 1) + row {
        return Vec::new();
    }
    (0..height as usize).flat_map(|y| padded[y * stride..y * stride + row].iter().copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_padded_to_256_bytes() {
        assert_eq!(padded_bytes_per_row(0), 0);
        assert_eq!(padded_bytes_per_row(1), 256);
        assert_eq!(padded_bytes_per_row(64), 256);
        assert_eq!(padded_bytes_per_row(65), 512);
        assert_eq!(padded_bytes_per_row(1280), 5120);
        assert_eq!(buffer_size(65, 3), 1536);
        assert_eq!(buffer_size(0, 10), 0);
    }

    #[test]
    fn unpadding_returns_exactly_the_pixels() {
        let (w, h) = (3u32, 2u32);
        let stride = padded_bytes_per_row(w) as usize;
        let mut buf = vec![0xEEu8; stride * h as usize];
        for y in 0..h as usize {
            for x in 0..(w * 4) as usize {
                buf[y * stride + x] = (y * 100 + x) as u8;
            }
        }
        let t = unpad_rows(&buf, w, h);
        assert_eq!(t.len(), 24);
        assert_eq!(t[0], 0);
        assert_eq!(t[11], 11);
        assert_eq!(t[12], 100);
        assert!(!t.contains(&0xEE));
        assert!(unpad_rows(&buf, 0, 2).is_empty() && unpad_rows(&buf, 3, 0).is_empty());
        assert!(unpad_rows(&buf[..10], 3, 2).is_empty(), "too short");
    }
}
