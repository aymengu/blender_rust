//! WGSL of the GPU solid pass and the Rust mirror of its uniform block.

pub const SOURCE: &str = include_str!("solid.wgsl");

/// `struct SolidU` of solid.wgsl: same field order, 16-byte aligned columns.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SolidUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub light_dir: [f32; 4],
    pub color: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;
    use naga::{
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
        TypeInner,
    };

    #[test]
    fn solid_shader_is_valid_with_vs_and_fs() {
        let module = wgsl::parse_str(SOURCE).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SOURCE)));
        Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module).unwrap();
        let names: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"vs") && names.contains(&"fs"), "{names:?}");
    }

    #[test]
    fn the_uniform_struct_matches_the_rust_mirror() {
        let module = wgsl::parse_str(SOURCE).unwrap();
        let (_, ty) = module.types.iter().find(|(_, t)| t.name.as_deref() == Some("SolidU")).expect("SolidU");
        let TypeInner::Struct { span, members } = &ty.inner else { panic!("not a struct") };
        assert_eq!((*span as usize, members.len()), (std::mem::size_of::<SolidUniforms>(), 3));
        assert_eq!(std::mem::size_of::<SolidUniforms>(), 96);
    }
}
