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
    let Some((row, stride)) = row_layout(padded, width, height) else { return Vec::new() };
    let mut out = Vec::with_capacity(row * height as usize);
    for y in 0..height as usize {
        out.extend_from_slice(&padded[y * stride..y * stride + row]);
    }
    out
}

/// (tight row bytes, padded stride) when `padded` holds a full `width` x `height` readback, else `None`.
fn row_layout(padded: &[u8], width: u32, height: u32) -> Option<(usize, usize)> {
    let (row, stride) = ((width * BYTES_PER_PIXEL) as usize, padded_bytes_per_row(width) as usize);
    (row != 0 && height != 0 && padded.len() >= stride * (height as usize - 1) + row).then_some((row, stride))
}

/// Fused unpad + little-endian u32 decode, one pass, no intermediate Vec. `flip` writes the bottom row first.
pub fn unpad_u32(padded: &[u8], width: u32, height: u32, flip: bool) -> Vec<u32> {
    let Some((row, stride)) = row_layout(padded, width, height) else { return Vec::new() };
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u32; w * h];
    for (y, dst) in out.chunks_exact_mut(w).enumerate() {
        let sy = if flip { h - 1 - y } else { y };
        for (d, c) in dst.iter_mut().zip(padded[sy * stride..sy * stride + row].chunks_exact(4)) {
            *d = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
    }
    out
}

/// Same as `unpad_u32` for f32 values (depth readback).
pub fn unpad_f32_flipped(padded: &[u8], width: u32, height: u32) -> Vec<f32> {
    unpad_u32(padded, width, height, true).into_iter().map(f32::from_bits).collect()
}

/// Fused unpad + RGBA bytes to softbuffer pixels (`0x00RRGGBB`), top row first.
pub fn unpad_rgba_to_xrgb(padded: &[u8], width: u32, height: u32) -> Vec<u32> {
    let Some((row, stride)) = row_layout(padded, width, height) else { return Vec::new() };
    let mut out = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height as usize {
        out.extend(padded[y * stride..y * stride + row].chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
    }
    out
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

    #[test]
    fn fused_readbacks_match_the_staged_functions() {
        let (w, h) = (5u32, 3u32);
        let stride = padded_bytes_per_row(w) as usize;
        let buf: Vec<u8> = (0..stride * h as usize).map(|i| (i * 7 % 251) as u8).collect();
        let tight = unpad_rows(&buf, w, h);
        let words: Vec<u32> = tight.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let flip = |v: &[u32]| -> Vec<u32> { v.chunks_exact(w as usize).rev().flatten().copied().collect() };
        assert_eq!(unpad_u32(&buf, w, h, false), words);
        assert_eq!(unpad_u32(&buf, w, h, true), flip(&words));
        let f: Vec<u32> = unpad_f32_flipped(&buf, w, h).iter().map(|x| x.to_bits()).collect();
        assert_eq!(f, flip(&words));
        let x: Vec<u32> = tight.chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect();
        assert_eq!(unpad_rgba_to_xrgb(&buf, w, h), x);
        assert!(unpad_u32(&buf[..10], w, h, true).is_empty() && unpad_rgba_to_xrgb(&buf, 0, h).is_empty());
    }
}
