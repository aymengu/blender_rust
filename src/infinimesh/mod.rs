//! Native Infinimesh geometry engine: GPU-driven adaptive subdivision of quad patches.
//!
//! Migrated from github.com/aymenguentri1/infinimesh (same owner, no separate crate or dependency).
//! The shaders are copied verbatim from that repository's `src/*.wgsl`; see docs/INFINIMESH_INTEGRATION_MAP.md.
#![allow(dead_code)]

pub mod adaptive_lod;
pub mod culling;
pub mod displacement;
pub mod governor;
pub mod gpu_brush;
pub mod patch;
pub mod shaders;
pub mod stats;
mod stress_500m;
pub mod subdivision;
