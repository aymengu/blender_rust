//! Clamp shader node (`node_shader_clamp.cc`): `sh_node_clamp_declare` sockets (Value 1, Min 0, Max 1, both
//! limits -10000..10000), `node_shader_init_clamp` (type MinMax) and `sh_node_clamp_build_multi_function`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClampType {
    /// `NODE_CLAMP_MINMAX`: `min(max(value, min), max)`, so Min > Max yields Max.
    #[default]
    MinMax,
    /// `NODE_CLAMP_RANGE`: clamps between the two limits whichever is smaller.
    Range,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamp {
    pub kind: ClampType,
    pub value: f32,
    pub min: f32,
    pub max: f32,
}

impl Default for Clamp {
    fn default() -> Self {
        Clamp { kind: ClampType::MinMax, value: 1.0, min: 0.0, max: 1.0 }
    }
}

impl Clamp {
    /// Socket range of Min and Max.
    pub const LIMIT: f32 = 10000.0;

    /// The Result socket.
    pub fn result(&self) -> f32 {
        let (min, max) = (self.min.clamp(-Self::LIMIT, Self::LIMIT), self.max.clamp(-Self::LIMIT, Self::LIMIT));
        match self.kind {
            ClampType::MinMax => self.value.max(min).min(max),
            ClampType::Range if min < max => self.value.clamp(min, max),
            ClampType::Range => self.value.clamp(max, min),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_declared_ones() {
        let c = Clamp::default();
        assert_eq!((c.kind, c.value, c.min, c.max, c.result()), (ClampType::MinMax, 1.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn minmax_with_min_above_max_gives_max() {
        let c = Clamp { value: 5.0, min: 3.0, max: 2.0, ..Default::default() };
        assert_eq!(c.result(), 2.0);
        assert_eq!(Clamp { value: -1.0, ..Default::default() }.result(), 0.0);
    }

    #[test]
    fn range_swaps_the_bounds() {
        let c = Clamp { kind: ClampType::Range, value: 5.0, min: 3.0, max: 2.0 };
        assert_eq!(c.result(), 3.0);
        assert_eq!(Clamp { value: 0.0, ..c }.result(), 2.0);
        assert_eq!(Clamp { value: 2.5, ..c }.result(), 2.5);
    }
}
