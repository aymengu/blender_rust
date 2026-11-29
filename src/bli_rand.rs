//! `RandomNumberGenerator` (`BLI_rand.hh`) and `BLI_hammersley_1d` (`intern/rand.cc`). Pure, no GPU.

/// The `drand48` style generator behind `BLI_rng_new()` and `BLI_rng_get_*()`.
pub struct Rng {
    x: u64,
}

impl Rng {
    /// `seed()`: `(seed << 16) | 0x330E`.
    pub fn new(seed: u32) -> Self {
        Self { x: ((seed as u64) << 16) | 0x330E }
    }

    fn step(&mut self) {
        self.x = 0x5_DEEC_E66D_u64.wrapping_mul(self.x).wrapping_add(0xB) & 0x0000_FFFF_FFFF_FFFF;
    }

    /// `get_int32()`: the 31 high bits of the 48 bit state after one step.
    pub fn get_int32(&mut self) -> i32 {
        self.step();
        (self.x >> 17) as i32
    }

    /// `get_double()`: a value in [0, 1).
    pub fn get_double(&mut self) -> f64 {
        self.get_int32() as f64 / 2_147_483_648.0
    }

    /// `get_float()`: a value in [0, 1).
    pub fn get_float(&mut self) -> f32 {
        self.get_int32() as f32 / 2_147_483_648.0
    }
}

/// `radical_inverse`: the bits of `n` mirrored around the binary point (Wong, Appendix: Source Code 1).
fn radical_inverse(mut n: u32) -> f64 {
    let mut u = 0.0;
    let mut p = 0.5;
    while n != 0 {
        if n & 1 != 0 {
            u += p;
        }
        p *= 0.5;
        n >>= 1;
    }
    u
}

/// `BLI_hammersley_1d`.
pub fn hammersley_1d(n: u32) -> f64 {
    radical_inverse(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..100 {
            let (x, y) = (a.get_double(), b.get_double());
            assert_eq!(x, y);
            assert!((0.0..1.0).contains(&x));
        }
        assert_ne!(Rng::new(1).get_int32(), Rng::new(2).get_int32());
        assert!((0.0..1.0).contains(&Rng::new(3).get_float()));
    }

    #[test]
    fn drand48_first_value_of_seed_zero() {
        // x0 = 0x330E; x1 = (0x5DEECE66D * 0x330E + 0xB) mod 2^48; get_int32 = x1 >> 17
        let x1 = (0x5_DEEC_E66D_u64.wrapping_mul(0x330E).wrapping_add(0xB)) & 0xFFFF_FFFF_FFFF;
        assert_eq!(Rng::new(0).get_int32(), (x1 >> 17) as i32);
    }

    #[test]
    fn radical_inverse_mirrors_the_bits() {
        let expect = [0.0, 0.5, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875];
        for (n, e) in expect.into_iter().enumerate() {
            assert_eq!(hammersley_1d(n as u32), e);
        }
    }
}
