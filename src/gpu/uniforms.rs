//! The frame uniform block: `struct U` of `infinimesh/shaders/common.wgsl` (in infinimesh's `Uniforms`), same field
//! order. `cfg0..cfg3` are packed knobs: cfg0 = [lmax (<= 24), target_px * lod_scale, disp_res, patch_count],
//! cfg1 = [noise on, noise amp, lod on, hiz on], cfg2 = [display mode, hiz mips, cone slack, cull margin],
//! cfg3 = [list capacity, tile level, 0, 0]. Per-frame view data as in `draw_view.cc` (`DRW_view` matrices and planes).

use bytemuck::{Pod, Zeroable};

/// Deepest quadtree level the shaders can address (`SHADER_MAX_LEVEL`).
pub const MAX_LEVEL: u32 = 24;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Uniforms {
    pub view_proj: [[f32; 4]; 4],
    pub prev_vp: [[f32; 4]; 4],
    pub planes: [[f32; 4]; 5],
    pub cam: [f32; 4],
    pub screen: [f32; 4],
    pub proj: [f32; 4],
    pub cfg0: [f32; 4],
    pub cfg1: [f32; 4],
    pub cfg2: [f32; 4],
    pub cfg3: [f32; 4],
    pub vpr: [f32; 4],
    pub cfg4: [f32; 4],
}

impl Uniforms {
    /// Packs `cfg0`: the level is clamped to `MAX_LEVEL`, bad scales (NaN, negative) become 0, and `patch_count` is
    /// stored as the `f32` value of the integer (exact up to 2^24 patches, the shader converts it back with `u32()`).
    pub fn set_lod(&mut self, lmax: u32, target_px: f32, lod_scale: f32, disp_res: u32, patch_count: u32) {
        let s = target_px * lod_scale;
        let s = if s.is_finite() && s > 0.0 { s } else { 0.0 };
        self.cfg0 = [lmax.min(MAX_LEVEL) as f32, s, disp_res as f32, patch_count as f32];
    }

    /// Patch count as the shader sees it (`cfg0.w`).
    pub fn patch_count(&self) -> u32 {
        self.cfg0[3] as u32
    }

    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::{front::wgsl, TypeInner};

    /// Member offsets and total size of `struct U`, as naga lays it out for a uniform buffer.
    fn naga_layout() -> (Vec<(String, u32)>, u32) {
        let src = crate::infinimesh::shaders::COMMON;
        let end = src.find("};").expect("struct U ends") + 2;
        let module = wgsl::parse_str(&src[..end]).expect("struct U parses");
        let (_, ty) = module.types.iter().find(|(_, t)| t.name.as_deref() == Some("U")).expect("U");
        match &ty.inner {
            TypeInner::Struct { members, span } => (members.iter().map(|m| (m.name.clone().unwrap(), m.offset)).collect(), *span),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn size_is_the_wgsl_struct_size_and_16_aligned() {
        let (_, span) = naga_layout();
        assert_eq!(std::mem::size_of::<Uniforms>() as u32, span);
        assert_eq!(span % 16, 0);
    }

    #[test]
    fn every_field_sits_at_the_wgsl_offset() {
        let u = Uniforms::default();
        let base = &u as *const _ as usize;
        let at = |p: *const u8| p as usize - base;
        let rust = [
            ("view_proj", at(&u.view_proj as *const _ as *const u8)),
            ("prev_vp", at(&u.prev_vp as *const _ as *const u8)),
            ("planes", at(&u.planes as *const _ as *const u8)),
            ("cam", at(&u.cam as *const _ as *const u8)),
            ("screen", at(&u.screen as *const _ as *const u8)),
            ("proj", at(&u.proj as *const _ as *const u8)),
            ("cfg0", at(&u.cfg0 as *const _ as *const u8)),
            ("cfg1", at(&u.cfg1 as *const _ as *const u8)),
            ("cfg2", at(&u.cfg2 as *const _ as *const u8)),
            ("cfg3", at(&u.cfg3 as *const _ as *const u8)),
            ("vpr", at(&u.vpr as *const _ as *const u8)),
            ("cfg4", at(&u.cfg4 as *const _ as *const u8)),
        ];
        let (wgsl_members, _) = naga_layout();
        assert_eq!(wgsl_members.len(), rust.len(), "same field count");
        for ((name, off), (wname, woff)) in rust.iter().zip(&wgsl_members) {
            assert_eq!(name, wname, "same order");
            assert_eq!(*off as u32, *woff, "{name}");
        }
    }

    #[test]
    fn cfg0_packing_clamps_and_round_trips() {
        let mut u = Uniforms::default();
        u.set_lod(40, 8.0, 0.5, 256, 123_456);
        assert_eq!(u.cfg0, [24.0, 4.0, 256.0, 123_456.0]);
        assert_eq!(u.patch_count(), 123_456);
        u.set_lod(3, 8.0, f32::NAN, 256, 1);
        assert_eq!(u.cfg0[1], 0.0);
        u.set_lod(3, 8.0, -2.0, 256, 1);
        assert_eq!(u.cfg0[1], 0.0);
        assert_eq!(u.as_bytes().len(), 352);
    }
}
