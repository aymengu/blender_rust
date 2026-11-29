//! wgpu device for the Infinimesh GPU path (`State::new` of infinimesh, `gpu_context.cc` role: one context owns the
//! device and queue). Headless: no surface is needed to cull and tessellate, so tests can create it. Unlike
//! infinimesh (which panics without an adapter) a machine without a usable GPU gives `None`, and the software
//! viewport stays in charge.

/// Features the GPU path can use when present; everything is optional.
pub fn wanted_features() -> wgpu::Features {
    wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::MULTI_DRAW_INDIRECT | wgpu::Features::INDIRECT_FIRST_INSTANCE | wgpu::Features::POLYGON_MODE_LINE
}

/// The wanted features that the adapter has (`pick_features`).
pub fn pick_features(available: wgpu::Features) -> wgpu::Features {
    wanted_features() & available
}

/// What the rest of the GPU path may rely on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuCaps {
    pub timestamps: bool,
    pub multi_draw: bool,
    pub indirect_first_instance: bool,
    pub wire: bool,
    pub max_storage_binding: u64,
    pub max_buffer: u64,
}

impl GpuCaps {
    pub fn from(features: wgpu::Features, limits: &wgpu::Limits) -> GpuCaps {
        GpuCaps {
            timestamps: features.contains(wgpu::Features::TIMESTAMP_QUERY),
            multi_draw: features.contains(wgpu::Features::MULTI_DRAW_INDIRECT),
            indirect_first_instance: features.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE),
            wire: features.contains(wgpu::Features::POLYGON_MODE_LINE),
            max_storage_binding: limits.max_storage_buffer_binding_size as u64,
            max_buffer: limits.max_buffer_size,
        }
    }
}

pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub caps: GpuCaps,
    /// Adapter name and backend, for the HUD.
    pub name: String,
}

impl GpuContext {
    /// Instance, high performance adapter and device with the optional features the adapter offers; `None` when there
    /// is no adapter or the device request fails. Never panics.
    pub fn new_headless() -> Option<GpuContext> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        let features = pick_features(adapter.features());
        let limits = adapter.limits();
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor { label: Some("infinimesh"), required_features: features, required_limits: limits.clone(), memory_hints: wgpu::MemoryHints::Performance },
            None,
        ))
        .ok()?;
        Some(GpuContext { device, queue, caps: GpuCaps::from(features, &limits), name: format!("{} · {:?}", info.name, info.backend) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_features_means_no_optional_capabilities() {
        let caps = GpuCaps::from(pick_features(wgpu::Features::empty()), &wgpu::Limits::downlevel_defaults());
        assert!(!caps.timestamps && !caps.multi_draw && !caps.indirect_first_instance && !caps.wire);
        assert_eq!(caps.max_storage_binding, wgpu::Limits::downlevel_defaults().max_storage_buffer_binding_size as u64);
    }

    #[test]
    fn only_wanted_features_are_requested() {
        let all = wgpu::Features::all();
        assert_eq!(pick_features(all), wanted_features());
        let some = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TEXTURE_COMPRESSION_BC;
        assert_eq!(pick_features(some), wgpu::Features::TIMESTAMP_QUERY);
        let caps = GpuCaps::from(pick_features(some), &wgpu::Limits::default());
        assert!(caps.timestamps && !caps.multi_draw);
    }

    #[test]
    fn creating_the_context_never_panics_and_reports_consistent_caps() {
        match GpuContext::new_headless() {
            None => {}
            Some(c) => {
                assert!(c.caps.max_storage_binding > 0 && c.caps.max_buffer > 0);
                assert!(!c.name.is_empty());
            }
        }
    }
}
