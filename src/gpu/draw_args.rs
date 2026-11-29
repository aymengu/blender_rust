//! Indirect draw argument buffer (`args` in `cull.wgsl`, `args_init` in infinimesh's `State::new`): per tile level
//! one `DrawIndexedIndirect` record of 5 u32 `[index_count, instance_count, first_index, base_vertex, first_instance]`
//! (the draw record layout of `draw_command.cc` `DrawIndirect`), followed by the statistic counters. The cull pass
//! bumps `instance_count` of the level it emits into; everything else is set once.

use crate::infinimesh::patch::{ARGS_U32, STAT_BASE};

/// Tile levels with an indirect draw (grid 1..512 per tile edge; `NL` of `cull.wgsl`).
pub const LEVELS: usize = 10;
/// u32 per draw record.
pub const RECORD_U32: usize = 5;
/// Byte stride of a record, the offset step of `draw_indexed_indirect`.
pub const RECORD_BYTES: u64 = (RECORD_U32 * 4) as u64;
/// Counters after the records (`STAT + 0..6` in `cull.wgsl`).
pub const STAT_COUNTERS: usize = 6;

/// Indices of the grid of level `level` (`2^level` quads per edge, two triangles each): `6 * 4^level`;
/// `None` when that does not fit a u32 (level 15 and up).
pub fn index_count(level: u32) -> Option<u32> {
    4u32.checked_pow(level)?.checked_mul(6)
}

/// Byte offset of the record of `level` in the args buffer.
pub fn record_offset(level: usize) -> u64 {
    level as u64 * RECORD_BYTES
}

/// The buffer as created: index counts set, every instance count and counter zero.
pub fn initial_args() -> [u32; ARGS_U32] {
    let mut a = [0u32; ARGS_U32];
    for l in 0..LEVELS {
        a[l * RECORD_U32] = index_count(l as u32).expect("levels < 15");
    }
    a
}

/// What the `reset` entry point of `cull.wgsl` does at the start of a frame: zero every instance count and the
/// counters, keep the index counts. Shorter slices are handled without panicking (only the words that exist).
pub fn reset_args(args: &mut [u32]) {
    for l in 0..LEVELS {
        if let Some(w) = args.get_mut(l * RECORD_U32 + 1) {
            *w = 0;
        }
    }
    for i in 0..STAT_COUNTERS {
        if let Some(w) = args.get_mut(STAT_BASE + i) {
            *w = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `const <name>: u32 = <n>u;` in a WGSL source.
    fn wgsl_const(src: &str, name: &str) -> u32 {
        let key = format!("const {name}: u32 = ");
        let at = src.find(&key).unwrap_or_else(|| panic!("{name}")) + key.len();
        src[at..].split('u').next().unwrap().trim().parse().unwrap()
    }

    #[test]
    fn layout_matches_the_cull_shader_constants() {
        let cull = crate::infinimesh::shaders::CULL;
        assert_eq!(wgsl_const(cull, "NL") as usize, LEVELS);
        assert_eq!(wgsl_const(cull, "STAT") as usize, STAT_BASE);
        assert_eq!(STAT_BASE, LEVELS * RECORD_U32, "counters follow the records directly");
        assert_eq!(ARGS_U32, STAT_BASE + STAT_COUNTERS);
        /* The shader addresses the instance count as `lvl * 5 + 1`. */
        assert!(cull.contains("args[lvl * 5u + 1u]"));
    }

    #[test]
    fn initial_args_have_index_counts_and_nothing_else() {
        let a = initial_args();
        for l in 0..LEVELS {
            assert_eq!(a[l * 5], 6 * 4u32.pow(l as u32));
            assert_eq!(&a[l * 5 + 1..l * 5 + 5], &[0, 0, 0, 0]);
        }
        assert!(a[STAT_BASE..].iter().all(|&w| w == 0));
        assert_eq!(a[5], 24, "level 1: 2x2 quads, 24 indices");
    }

    #[test]
    fn reset_zeroes_instance_counts_and_counters_only() {
        let mut a = initial_args();
        for l in 0..LEVELS {
            a[l * 5 + 1] = 99;
        }
        a[STAT_BASE + 3] = 5;
        reset_args(&mut a);
        for l in 0..LEVELS {
            assert_eq!(a[l * 5], index_count(l as u32).unwrap(), "index count kept");
            assert_eq!(a[l * 5 + 1], 0);
        }
        assert!(a[STAT_BASE..].iter().all(|&w| w == 0));
        reset_args(&mut []);
        reset_args(&mut [1u32; 7]);
    }

    #[test]
    fn index_count_overflow_is_none_and_offsets_step_by_20_bytes() {
        assert_eq!(index_count(0), Some(6));
        assert_eq!(index_count(14), Some(1_610_612_736));
        assert_eq!(index_count(15), None);
        assert_eq!(index_count(40), None);
        assert_eq!(record_offset(0), 0);
        assert_eq!(record_offset(9), 180);
    }
}
