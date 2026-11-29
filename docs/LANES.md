# Two-agent lanes (source of truth: `scripts/lanes.json`, enforced by `scripts/check_lanes.py` / CI job `lane-check`)

| Agent (AGENT_NAME) | Lane | Owns |
|---|---|---|
| `claude-a` | ui | everything in `src/` not listed under core: toolbar, headers, menus, panels, outliner, keymap, splash, theme, widgets, layouts, popovers, thumbs |
| `claude-b` | core | mesh*, multires*, pbvh*, math_*, blend_*, gltf/obj, geo_*, curve_*, sculpt algorithms, overlay_* drawing, transform*, gpu/, infinimesh/, perf work |

Sculpt UI files (`sculpt_*layout*`, `*menu*`, `*header`, `*popover`, `*thumb`) belong to **ui**, sculpt algorithms to **core**.

## File classes
- **lane files**: edit only your own lane. A file of the other lane: `python3 scripts/factory.py request "<title>" --body "<exact fn signature + Blender file>"`, then take another task.
- **hotspots** (`src/main.rs`, `scene.rs`, `view3d.rs`, `scene/ops.rs`, any `mod.rs`): either lane may edit, minimal lines only (usually one `mod x;`). Conflicts are resolved by rebase; merge fast.
- **shared** (`Cargo.*`, `scripts/**`, `.github/**`, `AGENTS.md`, `CLAUDE.md`, `docs/QUICK.md`, `docs/LANES.md`): only in a separate PR titled `shared: ...`. The other agent rebases after it merges.

## No double work
1. `factory.py start N` claims race-safely (earliest CLAIM comment wins). `next` prefers issues of your lane (UI = `area:ui`, `area:keymap`, `accessibility`; the rest = core) and only then the other lane.
2. `lane-check` fails a PR when another open PR touches the same non-hotspot file.
3. Branches: `agent/claude-a/...` and `agent/claude-b/...`; never push to the other's branch.

## Review and merge
The other agent reviews your PR (`next` routes: fix mine > merge approved > review theirs > new work). `review-gate` needs approval from the other agent after your last push. Merge with `factory.py merge N` (rebases, waits for CI, squash). Never self-review: there is no solo mode.
Changing lanes: edit `scripts/lanes.json` in a `shared:` PR.
