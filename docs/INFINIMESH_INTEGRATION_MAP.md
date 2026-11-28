# Infinimesh → Blender Rust: Phase 1 audit and integration map

Status: **audit only. No source has been migrated yet.** Nothing here is claimed as working.
Basis: both repos cloned (HEAD, 2026-11-28); full file inventory, Infinimesh item index of `main.rs` (11,700 lines),
`docs/ARCHITECTURE.md`, shader entry points, Blender Rust `main.rs`/`sculpt.rs`/`undo_stack.rs`/`mesh.rs`/`Cargo.toml`.
Not yet read line by line: `State::render` (≈ lines 6138–7100), the shader bodies, and most of Blender Rust's 1,800+ files.

## 1. What each project is

| | Infinimesh | Blender Rust |
|---|---|---|
| Size | 11.7k-line `main.rs` + 5 WGSL (1,100 lines) + `bench.rs`, `gpu_timer.rs`, `tests/shaders.rs` | ~70k lines in ~400 modules |
| Window / loop | winit 0.30, own `App`/`State` | winit 0.30, own `App` (`main.rs:403`, `softbuffer::Surface`) |
| Rendering | wgpu 22.1 (compute cull + indirect draw) | **CPU software rasterizer** (`workbench.rs`, `taa.rs`, `overlay_*`) into a softbuffer pixel buffer; the whole UI is CPU-drawn too |
| Geometry | quad patches, never stores fine geometry; displacement in f16 tile pool | `Mesh { verts: Vec<[f32;3]>, faces: Vec<Vec<u32>> }` (n-gons), PBVH, multires |
| Sculpt | GPU brush writes f16 displacement texels | CPU brushes mutating `Mesh` (`sculpt*.rs`, ~40 files) |
| Undo | whole-tile copies into 256 slots (`UndoBook`) | generic `UndoStack<T>` + `mesh_undo.rs` |
| Deps | wgpu =22.1.0, glam 0.29, bytemuck, pollster, image, windows-sys; naga (dev) | winit, softbuffer, fontdue, ruzstd, gif |
| License | **no LICENSE file in the repo** (same owner) | GPLv3 |
| Release profile | panic = unwind | panic = **abort** |

## 2. Infinimesh pipeline (from docs + entry points)

1. Uniforms (`Uniforms` ↔ WGSL `struct U`, same field order, cfg0..cfg3 packed knobs).
2. `brush.wgsl` compute (while sculpting): per touched patch, 8x8 texel blocks, atomic CAS on packed f16 pairs.
3. `cull.wgsl`: `reset`, `cull` (1 thread/patch: sphere → normal cone → Hi-Z → quadtree DFS with 128-entry stack → emit tiles),
   optional node-queue variant (`seed`, `next_round`, `expand`, `drain`).
4. `shader.wgsl`: `vs` rebuilds vertices from (patch, tile, index) + displacement, `fs` shading; 10 `draw_indexed_indirect` / `draw_indirect` calls (levels 0..9).
5. `hiz.wgsl`: depth → min mip chain for next frame.
6. Stats readback adjusts `lod_scale` to hold `QUAD_BUDGET`.

Encodings that must stay bit-identical (cull writes, shader reads): `lists` vec4<u32> packing, `args` layout (5 u32/level, `STAT=50..52`, `ARGS_U32=56`), `ptable`, tile = 257² f16 texels.

## 3. Migration map (proposed)

| Infinimesh source | Target in Blender Rust |
|---|---|
| `main.rs` consts (30–49), `Uniforms`, `OVert`, `PBGpu`, `BrushU`, `PatchCpu`, `build_bounds`, `make_cdata`, `face_sums` | `src/infinimesh/patch.rs` |
| `Mesh`, `build_mesh_ex`, `refine_mesh*` (Catmull-Clark, quad split), `weld_by_position`, `limit_positions`, `cc_limit_vertex`, `limit_patch_reference`, `eval_pos/nrm_cpu` | `src/infinimesh/subdivision.rs` (+ `Mesh`⇄`PatchMesh` conversion; n-gon → quads, boundary, adjacency) |
| `tile_bytes*`, `pool_capacity`, `TileLru`, `resample_double`, `disp_sample_cpu`, border reconcile fns, `f16` helpers, `.mpz` codec (`mpz_*`, `oct_*`) | `src/infinimesh/displacement.rs` |
| `next_lod_scale*`, `tile_error_px`, `level_with_hysteresis`, `allocate_levels*`, `SagePatch`, `plan_frame`, `PatchSelfInfo`, residency/upload planning | `src/infinimesh/adaptive_lod.rs` |
| `cull.wgsl`, `hiz.wgsl`, `CullNode`/`pack_*`, `frustum_planes`, `Hiz`, `record_hiz`, `record_cull_queue`, `phase2_*`, list-entry packing | `src/infinimesh/culling.rs` + `shaders/` |
| `brush.wgsl`, `BrushU`, `DirtyBlocks`, `JournalBook`, `UndoBook`, `smooth_taps`, brush dispatch inside `State::render` | `src/infinimesh/gpu_brush.rs` |
| `PatchGrid`, `PickId`, `unproject_depth`, `pick_sync`, `PICK_NONE` | `src/infinimesh/picking.rs` |
| `common.wgsl`, `shader.wgsl`, `cull.wgsl`, `brush.wgsl`, `hiz.wgsl` | `src/infinimesh/shaders/*.wgsl` (unchanged first, `include_str!`) |
| `tests/shaders.rs` (naga validation), pure-function unit tests inside `main.rs` | `src/infinimesh/**` `#[cfg(test)]` + `tests/` |
| `gpu_timer.rs`, `bench.rs` | `src/infinimesh/gpu_timer.rs` (needed by budget logic); bench stays out |
| **Not migrated**: `App`, `Ui`, `Overlay`, `Camera`, `Button`, glyph font, OBJ loader, FBX/glTF exporters (Blender Rust has its own UI, camera, importers/exporters; exporters may be ported later as baking targets) | — |

## 4. Blender Rust touch points

- **Viewport** (`view3d.rs`, `workbench.rs`, `overlay_*`, `taa.rs`): CPU rasterizer. Infinimesh objects need a GPU path.
- **Window** (`main.rs:403`, `resumed` at 689): `softbuffer::Surface`. Must become a wgpu surface (or keep softbuffer and read back; see §5).
- **Sculpt** (`sculpt.rs` `Session`, `cast`, `dab`; 40 brush files): CPU, `Mesh`-based. GPU path must hook `Session` stroke lifecycle.
- **Undo** (`undo_stack.rs`, `mesh_undo.rs`): needs a displacement-step type.
- **Modifiers** (`modifiers.rs`, `multires*.rs`): Infinimesh evaluation is a new "geometry mode", not a modifier; multires overlaps conceptually.
- **Save/load** (`blend_*.rs` readers, `scene.rs`): displacement needs a persistence format (`.mpz` codec or a scene sidecar).

## 5. Conflicts and risks (need a decision)

1. **Architecture of the viewport (largest decision).** Blender Rust draws everything on the CPU. Options:
   - **A (recommended):** keep the CPU-drawn UI; create a wgpu surface, upload the UI buffer as a texture each frame, and composite the GPU viewport into the 3D region. Preserves all UI/overlays; GPU only owns the Infinimesh objects. Traditional meshes stay on the CPU rasterizer (composited with depth).
   - B: port the whole UI to wgpu. Weeks of work, very high regression risk.
2. **Repo rules conflict.** `CLAUDE.md`/`docs/QUICK.md` say: port only from real Blender files; PRs ≤ 400 lines (CI fails > 600); never push to main. This task is not a Blender port and is far larger than one PR. It needs your explicit exception plus a plan of small PRs (e.g. one per file in `src/infinimesh/`).
3. **No push access** from this session (no `GH_TOKEN`); work stays local until a token is provided.
4. **Dependencies to add** (and only these): `wgpu =22.1.0`, `glam 0.29`, `bytemuck`, `pollster`; `naga 22.1` dev-only. `image` / `windows-sys` only if later needed. `panic = "abort"` in release must be checked against wgpu error handling.
5. **No GPU in this sandbox.** `cargo check`/`test` and naga shader validation are possible; real rendering, GPU brush and undo-on-GPU cannot be verified here unless a software Vulkan (lavapipe) works. Anything GPU-side must be reported as "compiles, not run" until tested on your machine.
6. **License:** Infinimesh has no LICENSE; both are yours, so copying is fine, but headers should state origin. Blender Rust is GPLv3.
7. Known upstream weak points carried over (documented in `ARCHITECTURE.md`): approximate patch surface (bilinear + tangent blend 0.75), border texels not guaranteed equal after sculpt, whole-tile undo, ~8k editable patches.

## 6. Proposed order (each step builds; ≤ 400-line PRs where possible)

1. Toolchain + baseline `cargo check` (done: Rust 1.100 from conda-forge; baseline compiles).
2. Add deps + empty `src/infinimesh/mod.rs`; copy 5 WGSL verbatim; naga validation test.
3. Pure CPU modules with their unit tests: `patch`, `subdivision`, `displacement`, `adaptive_lod`, `picking` (no GPU needed).
4. `Mesh` ⇄ patch conversion, bake back to `Mesh`.
5. GPU device + surface in Blender Rust (decision A), culling + render passes.
6. GPU brush wired into `sculpt::Session`; undo step type.
7. Geometry-mode selector, save/load, export, regression pass.
