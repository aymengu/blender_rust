//! GPU displacement brush support: undo book (whole-tile slots), dirty-block tracking, stroke journal, page table
//! entries and smoothing taps. The compute pass is `shaders/brush.wgsl`.
//!
//! Migrated from Infinimesh `src/main.rs`; logic unchanged. Also carries the brush/seam and level-error tests that
//! were held back from the displacement PR for size.

#[cfg(test)]
use super::culling::*;
#[cfg(test)]
use super::displacement::*;
use super::patch::*;

/// Undo bookkeeping: a fixed pool of tile-copy slots, one stack entry per finished stroke.
/// When the pool is empty the oldest stroke is evicted so the newest strokes stay undoable.
pub struct UndoBook {
    stack: Vec<Vec<(u32, u32)>>,
    free: Vec<u32>,
    stroke: Vec<(u32, u32)>,
    seen: std::collections::HashSet<u32>,
    cap: u32,
}

impl UndoBook {
    fn new(cap: u32) -> Self {
        Self { stack: Vec::new(), free: (0..cap).rev().collect(), stroke: Vec::new(), seen: Default::default(), cap }
    }
    fn clear(&mut self) {
        *self = Self::new(self.cap);
    }
    fn in_stroke(&self) -> bool {
        !self.seen.is_empty()
    }
    /// First touch of `tile` in this stroke: returns the slot its pre-stroke copy must be saved to (None if already saved or no slot).
    fn touch(&mut self, tile: u32) -> Option<u32> {
        if !self.seen.insert(tile) {
            return None;
        }
        if self.free.is_empty() && !self.stack.is_empty() {
            let old = self.stack.remove(0);
            self.free.extend(old.into_iter().map(|(_, s)| s));
        }
        let slot = self.free.pop()?;
        self.stroke.push((tile, slot));
        Some(slot)
    }
    fn end_stroke(&mut self) {
        if !self.stroke.is_empty() {
            let st = std::mem::take(&mut self.stroke);
            self.stack.push(st);
        }
        self.seen.clear();
    }
    /// Pops the newest stroke; its (tile, slot) pairs must be restored by the caller. Slots return to the pool.
    fn undo(&mut self) -> Vec<(u32, u32)> {
        let st = self.stack.pop().unwrap_or_default();
        self.free.extend(st.iter().map(|&(_, s)| s));
        st
    }
}

/// CPU mirror of the smooth-brush tap pattern in brush.wgsl for texel (tx, ty) of a (d+1)^2 tile.
/// Border texels are shared with the neighbour patch, so they are smoothed only along the edge; corners are not smoothed.
#[allow(dead_code)]
pub fn smooth_taps(tx: u32, ty: u32, d: u32) -> Vec<(u32, u32)> {
    let (xl, xr) = (tx.saturating_sub(1), (tx + 1).min(d));
    let (yu, yd) = (ty.saturating_sub(1), (ty + 1).min(d));
    let on_x = tx == 0 || tx == d;
    let on_y = ty == 0 || ty == d;
    match (on_x, on_y) {
        (true, true) => vec![],
        (false, true) => vec![(xl, ty), (xr, ty)],
        (true, false) => vec![(tx, yu), (tx, yd)],
        _ => vec![(xl, ty), (xr, ty), (tx, yu), (tx, yd)],
    }
}

/// Dirty-block bitmap of one displacement tile ((d+1)^2 texels) in 16 x 16 texel blocks (not wired; for the stroke journal).
#[allow(dead_code)]
pub const DIRTY_BLOCK: u32 = 16;

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirtyBlocks {
    d: u32,
    n: u32,
    bits: Vec<bool>,
}

#[allow(dead_code)]
impl DirtyBlocks {
    fn new(d: u32) -> Self {
        let n = (d + 1 + DIRTY_BLOCK - 1) / DIRTY_BLOCK;
        Self { d, n, bits: vec![false; (n * n) as usize] }
    }

    /// Marks every block touched by the inclusive texel rect, clamped to the tile. An empty/inverted rect marks nothing.
    fn mark_rect(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        if x1 < x0 || y1 < y0 || x0 > self.d || y0 > self.d {
            return;
        }
        let (x1, y1) = (x1.min(self.d), y1.min(self.d));
        for by in y0 / DIRTY_BLOCK..=y1 / DIRTY_BLOCK {
            for bx in x0 / DIRTY_BLOCK..=x1 / DIRTY_BLOCK {
                self.bits[(by * self.n + bx) as usize] = true;
            }
        }
    }

    fn iter(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let n = self.n;
        self.bits.iter().enumerate().filter(|(_, &b)| b).map(move |(i, _)| (i as u32 % n, i as u32 / n))
    }

    fn count(&self) -> usize {
        self.bits.iter().filter(|&&b| b).count()
    }
}

/// Word spans (offset, count) of a tile's packed f16-pair layout (texel idx = y * (d+1) + x, two texels per u32, even stride as in
/// `tile_bytes`) that cover every texel row of every dirty block. Sorted, merged, never beyond the tile. Not wired.
#[allow(dead_code)]
pub fn dirty_word_spans(b: &DirtyBlocks) -> Vec<(u32, u32)> {
    let s = b.d + 1;
    let tile_words = ((s * s + 1) & !1) / 2;
    let mut v: Vec<(u32, u32)> = Vec::new();
    for (bx, by) in b.iter() {
        let xs = bx * DIRTY_BLOCK;
        let xe = (xs + DIRTY_BLOCK - 1).min(b.d);
        for y in by * DIRTY_BLOCK..=((by + 1) * DIRTY_BLOCK - 1).min(b.d) {
            let w0 = (y * s + xs) / 2;
            let w1 = ((y * s + xe) / 2).min(tile_words - 1);
            v.push((w0, w1 - w0 + 1));
        }
    }
    v.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (o, n) in v {
        match out.last_mut() {
            Some(l) if o <= l.0 + l.1 => l.1 = l.1.max(o + n - l.0),
            _ => out.push((o, n)),
        }
    }
    out
}

/// One journalled tile: the word spans saved from it and the logical byte offset of its saved data in the journal pool.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    tile: u32,
    spans: Vec<(u32, u32)>,
    offset: u64,
}

/// Byte-budgeted undo journal (not wired; will replace the slot-count `UndoBook`). Offsets are logical and grow monotonically;
/// the pool is a ring of `budget` bytes, so physical position is `offset % budget`.
#[allow(dead_code)]
pub struct JournalBook {
    budget: u64,
    stack: Vec<Vec<JournalEntry>>,
    stroke: Vec<JournalEntry>,
    stroke_bytes: u64,
    used: u64,
    next_offset: u64,
}

#[allow(dead_code)]
impl JournalBook {
    fn new(budget: u64) -> Self {
        Self { budget, stack: Vec::new(), stroke: Vec::new(), stroke_bytes: 0, used: 0, next_offset: 0 }
    }

    fn entry_bytes(spans: &[(u32, u32)]) -> u64 {
        spans.iter().map(|&(_, n)| n as u64 * 4).sum()
    }

    /// Adds a tile's pre-stroke spans to the current stroke. Older strokes are evicted until it fits; None (nothing recorded)
    /// when the stroke alone would exceed the budget.
    fn add(&mut self, tile: u32, spans: Vec<(u32, u32)>) -> Option<u64> {
        let bytes = Self::entry_bytes(&spans);
        if self.stroke_bytes + bytes > self.budget {
            return None;
        }
        while self.used + bytes > self.budget && !self.stack.is_empty() {
            let old = self.stack.remove(0);
            self.used -= old.iter().map(|e| Self::entry_bytes(&e.spans)).sum::<u64>();
        }
        let offset = self.next_offset;
        self.next_offset += bytes;
        self.used += bytes;
        self.stroke_bytes += bytes;
        self.stroke.push(JournalEntry { tile, spans, offset });
        Some(offset)
    }

    fn end_stroke(&mut self) {
        if !self.stroke.is_empty() {
            self.stack.push(std::mem::take(&mut self.stroke));
        }
        self.stroke_bytes = 0;
    }

    /// Pops the newest finished stroke; entries come back in the order they were added.
    fn undo(&mut self) -> Vec<JournalEntry> {
        let st = self.stack.pop().unwrap_or_default();
        self.used -= st.iter().map(|e| Self::entry_bytes(&e.spans)).sum::<u64>();
        st
    }
}

/// Sparse displacement page-table entry (not wired yet): tile slot in bits 0..24, resolution level in bits 24..27
/// (texels per side = 32 << level, level 3 = today's 256), flags in bits 27..32. `NO_TILE` (all ones) means no tile,
/// so the largest valid slot is `PAGE_SLOT_MAX` (0xFFFFFE) and the all-ones word can never be a real entry.
#[allow(dead_code)]
pub const PAGE_SLOT_MAX: u32 = 0x00FF_FFFE;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageEntry {
    slot: u32,
    level: u32,
    flags: u32,
}

#[allow(dead_code)]
impl PageEntry {
    fn res(self) -> u32 {
        32 << self.level
    }

    /// None when a field does not fit (slot above PAGE_SLOT_MAX, level above 7, flags above 31).
    fn pack(self) -> Option<u32> {
        if self.slot > PAGE_SLOT_MAX || self.level > 7 || self.flags > 31 {
            return None;
        }
        Some(self.slot | (self.level << 24) | (self.flags << 27))
    }

    fn unpack(w: u32) -> Option<PageEntry> {
        if w == NO_TILE {
            return None;
        }
        Some(PageEntry { slot: w & 0x00FF_FFFF, level: (w >> 24) & 7, flags: w >> 27 })
    }
}

#[cfg(test)]
mod undo_book_tests {
    use super::*;

    fn stroke(b: &mut UndoBook, tiles: &[u32]) {
        for &t in tiles {
            b.touch(t);
        }
        b.end_stroke();
    }

    fn all_slots(b: &UndoBook) -> Vec<u32> {
        let mut v: Vec<u32> = b.free.clone();
        v.extend(b.stack.iter().flatten().map(|&(_, s)| s));
        v.extend(b.stroke.iter().map(|&(_, s)| s));
        v.sort();
        v
    }

    #[test]
    fn tile_saved_once_per_stroke() {
        let mut b = UndoBook::new(8);
        assert!(b.touch(5).is_some());
        assert!(b.touch(5).is_none());
        b.end_stroke();
        assert!(b.touch(5).is_some());
    }

    #[test]
    fn oldest_stroke_evicted_when_slots_run_out() {
        let mut b = UndoBook::new(4);
        stroke(&mut b, &[1, 2]);
        stroke(&mut b, &[3, 4]);
        stroke(&mut b, &[5, 6]);
        assert_eq!(b.stack.len(), 2);
        let newest = b.undo();
        assert_eq!(newest.iter().map(|p| p.0).collect::<Vec<_>>(), vec![5, 6]);
        let next = b.undo();
        assert_eq!(next.iter().map(|p| p.0).collect::<Vec<_>>(), vec![3, 4]);
        assert!(b.undo().is_empty());
    }

    #[test]
    fn slots_are_never_lost_or_duplicated() {
        let mut b = UndoBook::new(16);
        for i in 0..200u32 {
            let tiles: Vec<u32> = (0..(i % 5 + 1)).map(|k| i * 7 + k).collect();
            stroke(&mut b, &tiles);
            if i % 3 == 0 {
                b.undo();
            }
            assert_eq!(all_slots(&b), (0..16).collect::<Vec<_>>(), "iteration {i}");
        }
        b.clear();
        assert_eq!(all_slots(&b), (0..16).collect::<Vec<_>>());
        assert!(b.stack.is_empty() && !b.in_stroke());
    }

    #[test]
    fn single_stroke_larger_than_pool_keeps_what_fits() {
        let mut b = UndoBook::new(3);
        let saved = (0..10u32).filter(|&t| b.touch(t).is_some()).count();
        assert_eq!(saved, 3);
        b.end_stroke();
        assert_eq!(b.undo().len(), 3);
    }
}

#[cfg(test)]
mod brush_border_tests {
    use super::*;

    #[test]
    fn border_taps_stay_on_the_edge() {
        let d = 16;
        for k in 1..d {
            for &(tx, ty) in &[(k, 0), (k, d), (0, k), (d, k)] {
                for (x, y) in smooth_taps(tx, ty, d) {
                    assert!((x == 0 || x == d) && tx == x || (y == 0 || y == d) && ty == y, "tap ({x},{y}) left the edge of ({tx},{ty})");
                    assert!(x == tx || y == ty);
                }
            }
        }
    }

    #[test]
    fn corners_are_not_smoothed() {
        for &(tx, ty) in &[(0, 0), (8, 0), (0, 8), (8, 8)] {
            assert!(smooth_taps(tx, ty, 8).is_empty());
        }
    }

    #[test]
    fn neighbour_sees_the_same_taps_along_a_shared_edge() {
        // Neighbour patch indexes the shared edge reversed (k -> d-k); the tap sets must match as positions along the edge.
        let d = 32;
        for k in 1..d {
            let mut a: Vec<u32> = smooth_taps(k, 0, d).iter().map(|t| t.0).collect();
            let mut b: Vec<u32> = smooth_taps(d - k, 0, d).iter().map(|t| d - t.0).collect();
            a.sort();
            b.sort();
            assert_eq!(a, b, "edge position {k}");
        }
    }

    #[test]
    fn interior_uses_four_taps() {
        assert_eq!(smooth_taps(3, 4, 8).len(), 4);
    }

    #[test]
    fn brush_shader_keeps_the_border_rule() {
        let b = include_str!("shaders/brush.wgsl");
        assert!(b.contains("on_x && on_y") && b.contains("else if (on_y)") && b.contains("else if (on_x)"));
    }
}

#[cfg(test)]
mod brush_seam_tests {
    use super::*;

    const D: u32 = 4;
    const SA: f32 = 3.0;
    const SB: f32 = 1.5;

    /// A edge 1 and B edge 3 with equal world values; returns the two tiles.
    fn pair() -> (Vec<f32>, Vec<f32>) {
        let a: Vec<f32> = (0..25).map(|i| (i % 6) as f32 * 0.01).collect();
        let mut b = vec![0.0f32; 25];
        for i in 0..=D {
            b[(i * 5) as usize] = a[(i * 5 + D) as usize] * SA / SB;
        }
        (a, b)
    }

    fn stroke(a: &mut [f32], b: Option<&mut [f32]>, strength: f32, limit: f32) {
        // Same falloff on both sides of a border texel (same world position), different per texel along the edge.
        let mut b = b;
        for i in 0..=D {
            let f = 0.2 + 0.2 * i as f32;
            let ia = (i * 5 + D) as usize;
            a[ia] = brush_write_cpu(a[ia], strength, f, SA, limit);
            if let Some(b) = b.as_deref_mut() {
                let ib = (i * 5) as usize;
                b[ib] = brush_write_cpu(b[ib], strength, f, SB, limit);
            }
        }
    }

    #[test]
    fn two_tiles_stay_seam_free_after_a_stroke() {
        let (mut a, mut b) = pair();
        assert_eq!(border_mismatch(&a, SA, 1, &b, SB, 3, D, false), Some(0.0));
        stroke(&mut a, Some(&mut b), 0.05, 1.0e6);
        assert!(border_mismatch(&a, SA, 1, &b, SB, 3, D, false).unwrap() < 1e-5);
    }

    #[test]
    fn clamp_is_world_consistent() {
        let (mut a, mut b) = pair();
        stroke(&mut a, Some(&mut b), 100.0, 0.5);
        assert!(border_mismatch(&a, SA, 1, &b, SB, 3, D, false).unwrap() < 1e-5);
        assert!((a[4] * SA - 0.5).abs() < 1e-5);
    }

    #[test]
    fn neighbour_without_a_tile_leaves_a_seam() {
        // The brush returns early for ptable[pid] == NO_TILE, so B keeps displacement 0 while A's border moves.
        let (mut a, _) = pair();
        let b0 = vec![0.0f32; 25];
        a.iter_mut().for_each(|v| *v = 0.0);
        stroke(&mut a, None, 0.05, 1.0e6);
        assert!(border_mismatch(&a, SA, 1, &b0, SB, 3, D, false).unwrap() > 0.01);
    }
}

#[cfg(test)]
mod disp_level_error_tests {
    use super::*;

    fn sine(res: usize, k: f32) -> Vec<f32> {
        (0..res * res).map(|i| (std::f32::consts::TAU * k * (i % res) as f32 / (res - 1) as f32).sin()).collect()
    }

    #[test]
    fn flat_and_bad_inputs_give_zeros_of_the_right_length() {
        assert_eq!(disp_level_errors(&vec![0.0; 33 * 33], 33, 5), vec![0.0; 6]);
        assert_eq!(disp_level_errors(&vec![0.7; 33 * 33], 33, 5)[5], 0.0);
        assert_eq!(disp_level_errors(&[1.0, 2.0], 33, 4), vec![0.0; 5]);
        assert_eq!(disp_level_errors(&[1.0], 1, 2), vec![0.0; 3]);
        assert_eq!(disp_level_errors(&vec![f32::NAN; 9], 3, 20).len(), 13);
    }

    #[test]
    fn low_frequency_is_monotone_and_ends_at_zero() {
        let e = disp_level_errors(&sine(65, 1.0), 65, 8);
        assert!(e[0] > 0.9, "{e:?}");
        for w in e.windows(2) {
            assert!(w[1] <= w[0] + 1e-6, "{e:?}");
        }
        assert_eq!(e[6], 0.0, "2^6 cells = res - 1: every texel is a node");
        assert_eq!(e[8], 0.0);
    }

    #[test]
    fn high_frequency_needs_deeper_levels() {
        let (lo, hi) = (disp_level_errors(&sine(129, 1.0), 129, 7), disp_level_errors(&sine(129, 8.0), 129, 7));
        assert!(hi[3] > 0.5 && hi[5] < 0.3, "{hi:?}");
        assert!(lo[3] < hi[3] && lo[4] < 0.1, "{lo:?} {hi:?}");
        assert_eq!(hi[7], 0.0);
        assert!(hi.iter().all(|x| x.is_finite() && *x >= 0.0 && *x <= 2.0 + 1e-6));
    }
}
