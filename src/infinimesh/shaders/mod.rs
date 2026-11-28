//! WGSL sources. `COMMON` is prepended to the render, cull and brush shaders; `HIZ` stands alone
//! (assembled like `State::new` in Infinimesh's main.rs).

pub const COMMON: &str = include_str!("common.wgsl");
pub const BRUSH: &str = include_str!("brush.wgsl");
pub const HIZ: &str = include_str!("hiz.wgsl");
pub const RENDER: &str = include_str!("shader.wgsl");

/// Source of a shader that needs the shared `common.wgsl` prelude.
pub fn with_common(body: &str) -> String {
    format!("{}\n{}", COMMON, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };

    fn check(name: &str, src: &str) {
        let module = wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }

    #[test]
    fn brush_shader_is_valid() {
        check("brush.wgsl", &with_common(BRUSH));
    }

    #[test]
    fn hiz_shader_is_valid() {
        check("hiz.wgsl", HIZ);
    }

    #[test]
    fn render_shader_is_valid() {
        check("shader.wgsl", &with_common(RENDER));
    }

    #[test]
    fn vertex_shader_samples_patch_scale_once() {
        let src = RENDER;
        let vs = &src[src.find("fn vs(").unwrap()..];
        let vs = &vs[..vs.find("@fragment").unwrap()];
        assert_eq!(vs.matches("patch_s(").count(), 1, "vs must compute patch_s once per vertex");
        assert_eq!(vs.matches("ptable[").count(), 1, "vs must read ptable once per vertex");
        assert!(!vs.contains("disp_at("), "vs must use the hoisted disp_tile");
    }

    #[test]
    fn multi_instance_vertex_entry_exists_and_shares_the_core() {
        let src = RENDER;
        assert!(src.contains("fn vs_mi("), "vs_mi entry missing");
        assert_eq!(src.matches("return vs_core(vi").count(), 2, "vs and vs_mi must both call vs_core");
        assert!(src.matches("lists[").count() == 1, "the lists decode must live only in vs_core");
    }
}
