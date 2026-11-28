//! WGSL sources. `COMMON` is prepended to the render, cull and brush shaders; `HIZ` stands alone
//! (assembled like `State::new` in Infinimesh's main.rs).

pub const COMMON: &str = include_str!("common.wgsl");
pub const BRUSH: &str = include_str!("brush.wgsl");
pub const HIZ: &str = include_str!("hiz.wgsl");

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
}
