//! Multires modifier settings, panel layout and button actions as in Blender
//! (`MultiresModifierData`, DNA_modifier_types.h:1221 and its in-class defaults; `panel_draw` and the
//! subpanels, MOD_multires.cc:287-432; operators in `object_multires_modifier.cc`).
//!
//! Labels are the panel's text overrides where it has them (Levels Viewport / Sculpt / Render / Sculpt Base
//! Mesh) and the RNA names otherwise (rna_modifier.cc:3000: Optimal Display, Quality, UV Smooth, Boundary
//! Smooth, Use Creases, Use Custom Normals). Button state follows `enabled_set` / `active_set` of the draw code.
//! Subdivide runs the grid subdivide of `multires_subdivide.rs` in every mode: Linear is exact, Simple and
//! Catmull-Clark use the same linear grids until the tangent-space reshape is ported.

use crate::mesh::Mesh;
use crate::multires::Multires;
use crate::multires_layers::LayerStack;
use crate::multires_mdisps::MDisps;
use crate::multires_subdivide::subdivide_grids;

/// `MultiresSubdivideModeType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubdivideMode {
    CatmullClark,
    Simple,
    Linear,
}

/// `SUBSURF_UV_SMOOTH_*` entries shown by `rna_enum_subdivision_uv_smooth_items`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvSmooth {
    None,
    PreserveCorners,
    PreserveCornersAndJunctions,
    PreserveCornersJunctionsAndConcave,
    PreserveBoundaries,
    All,
}

/// `SUBSURF_BOUNDARY_SMOOTH_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundarySmooth {
    PreserveCorners,
    All,
}

/// A button of the panel (the operator it runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Subdivide(SubdivideMode),
    Unsubdivide,
    DeleteHigher,
    Reshape,
    ApplyBase { heuristic: bool },
    RebuildSubdiv,
    SaveExternal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultiresSettings {
    pub levels: Multires,
    /// `eMultiresModifierFlag_UseSculptBaseMesh`.
    pub use_sculpt_base_mesh: bool,
    /// `eMultiresModifierFlag_ControlEdges`, "Optimal Display".
    pub show_only_control_edges: bool,
    /// `eMultiresModifierFlag_UseCrease`.
    pub use_creases: bool,
    /// `eMultiresModifierFlag_UseCustomNormals`.
    pub use_custom_normals: bool,
    pub quality: i32,
    pub uv_smooth: UvSmooth,
    pub boundary_smooth: BoundarySmooth,
    /// One displacement grid per base corner (the `CD_MDISPS` layer).
    pub grids: Vec<MDisps>,
}

impl Default for MultiresSettings {
    /// The in-class initialisers of `MultiresModifierData`.
    fn default() -> Self {
        MultiresSettings {
            levels: Multires::default(),
            use_sculpt_base_mesh: false,
            show_only_control_edges: true,
            use_creases: true,
            use_custom_normals: false,
            quality: 4,
            uv_smooth: UvSmooth::PreserveBoundaries,
            boundary_smooth: BoundarySmooth::All,
            grids: Vec::new(),
        }
    }
}

/// One drawn row: a property (label) or an operator button; `enabled` is the grey-out of `enabled_set`
/// (object not in Edit Mode), `active` the dimming of `active_set`.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub action: Option<Action>,
    pub enabled: bool,
    pub active: bool,
}

/// A panel or subpanel in `panel_register` order.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

impl MultiresSettings {
    /// `multires_set_tot_level()` bookkeeping used by Subdivide.
    pub fn subdivide(&mut self, base: &Mesh, _mode: SubdivideMode, sculpt_mode: bool) {
        let top = self.levels.totlvl.max(0) as usize;
        subdivide_grids(base, &mut self.grids, top);
        self.levels.set_tot_level(top as i32 + 1, sculpt_mode);
    }

    /// `OBJECT_OT_multires_higher_levels_delete`: keeps the grids of the viewport level.
    pub fn delete_higher(&mut self) {
        let keep = self.levels.lvl.max(0);
        let mut lvl = self.levels.totlvl;
        while lvl > keep {
            for g in &mut self.grids {
                *g = crate::multires_settings::downsample(g);
            }
            lvl -= 1;
        }
        self.levels.totlvl = keep;
        self.levels.sculptlvl = self.levels.sculptlvl.min(keep);
        self.levels.renderlvl = self.levels.renderlvl.min(keep);
    }

    /// Sections of the panel: main, Subdivision, Shape, Generate, Advanced (`panel_register`, MOD_multires.cc:433).
    /// `sculpt_mode` is `OB_MODE_SCULPT` of the active object, `edit_mode` `OB_MODE_EDIT` of the object.
    pub fn sections(&self, sculpt_mode: bool, edit_mode: bool, is_external: bool) -> Vec<Section> {
        let row = |label, action, enabled, active| Row { label, action, enabled, active };
        let prop = |label| row(label, None, true, true);
        let op = |label, a| row(label, Some(a), !edit_mode, true);
        let displaced = self.levels.totlvl != 0;
        let mut generate = Vec::new();
        if self.levels.totlvl == 0 {
            generate.push(op("Rebuild Subdivisions", Action::RebuildSubdiv));
        }
        generate.push(if is_external {
            row("Pack External", None, !edit_mode, true)
        } else {
            op("Save External...", Action::SaveExternal)
        });
        let adv = |label| row(label, None, true, !displaced);
        vec![
            Section {
                title: "",
                rows: vec![
                    prop("Levels Viewport"),
                    prop("Sculpt"),
                    prop("Render"),
                    row("Sculpt Base Mesh", None, sculpt_mode, true),
                    prop("Optimal Display"),
                ],
            },
            Section {
                title: "Subdivision",
                rows: vec![
                    op("Subdivide", Action::Subdivide(SubdivideMode::CatmullClark)),
                    op("Simple", Action::Subdivide(SubdivideMode::Simple)),
                    op("Linear", Action::Subdivide(SubdivideMode::Linear)),
                    op("Unsubdivide", Action::Unsubdivide),
                    op("Delete Higher", Action::DeleteHigher),
                ],
            },
            Section {
                title: "Shape",
                rows: vec![
                    op("Reshape", Action::Reshape),
                    op("Apply Base", Action::ApplyBase { heuristic: true }),
                    op("Conform Base", Action::ApplyBase { heuristic: false }),
                ],
            },
            Section { title: "Generate", rows: generate },
            Section {
                title: "Advanced",
                rows: vec![
                    adv("Quality"),
                    row("UV Smooth", None, true, true),
                    row("Boundary Smooth", None, true, true),
                    adv("Use Creases"),
                    adv("Use Custom Normals"),
                ],
            },
        ]
    }
}

/// The Multires modifier of an object: settings plus the displacement layers (`CD_MDISPS` role).
#[derive(Clone, Debug, PartialEq)]
pub struct MultiresModifier {
    pub settings: MultiresSettings,
    pub layers: LayerStack,
}

impl MultiresModifier {
    /// What the Properties panel draws: the settings and the layer list without the grids (`LayerStack::without_grids`).
    pub fn view(&self) -> MultiresModifier {
        MultiresModifier { settings: self.settings.clone(), layers: self.layers.without_grids() }
    }

    /// A default modifier (`init_data`: all levels 0) for a base mesh with `corners` face corners.
    pub fn new(corners: usize) -> Self {
        MultiresModifier { settings: MultiresSettings::default(), layers: LayerStack::new(corners) }
    }

    /// The Subdivide button: one more level in every layer, `totlvl` and the other levels follow.
    pub fn subdivide(&mut self, _mode: SubdivideMode, sculpt_mode: bool) {
        self.layers.add_level();
        self.settings.levels.set_tot_level(self.layers.top_level() as i32, sculpt_mode);
    }

    /// `MOD_multires.cc` `modify_mesh()`: the input mesh subdivided to the viewport level with the layers
    /// applied. A mesh whose corner count differs from the stored grids (an earlier modifier changed the
    /// topology) is passed through, as Blender does when the grids no longer match.
    pub fn apply(&self, mesh: &Mesh) -> Mesh {
        let corners: usize = mesh.faces.iter().map(|f| f.len()).sum();
        let level = self.settings.levels.level(false, false, None).max(0) as usize;
        if level == 0 || self.layers.final_grids().len() != corners {
            return mesh.clone();
        }
        self.layers.evaluate(mesh, level)
    }
}

/// One level down: every second point of the grid (`multires_copy_grid()` with `skip = 2`).
pub fn downsample(g: &MDisps) -> MDisps {
    let lvl = g.level();
    if lvl <= 1 {
        return MDisps::default();
    }
    let mut out = MDisps::new(lvl - 1);
    out.copy_grid(g, crate::multires_mdisps::SIDE_TOT[lvl - 1], crate::multires_mdisps::SIDE_TOT[lvl]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_dna_struct() {
        let s = MultiresSettings::default();
        assert_eq!(s.levels, Multires::default());
        assert!(s.show_only_control_edges && s.use_creases);
        assert!(!s.use_custom_normals && !s.use_sculpt_base_mesh);
        assert_eq!((s.quality, s.uv_smooth, s.boundary_smooth), (4, UvSmooth::PreserveBoundaries, BoundarySmooth::All));
    }

    #[test]
    fn rows_and_labels_follow_blender_order() {
        let s = MultiresSettings::default().sections(false, false, false);
        let titles: Vec<_> = s.iter().map(|x| x.title).collect();
        assert_eq!(titles, ["", "Subdivision", "Shape", "Generate", "Advanced"]);
        let labels = |i: usize| s[i].rows.iter().map(|r| r.label).collect::<Vec<_>>();
        assert_eq!(labels(0), ["Levels Viewport", "Sculpt", "Render", "Sculpt Base Mesh", "Optimal Display"]);
        assert_eq!(labels(1), ["Subdivide", "Simple", "Linear", "Unsubdivide", "Delete Higher"]);
        assert_eq!(labels(2), ["Reshape", "Apply Base", "Conform Base"]);
        assert_eq!(labels(3), ["Rebuild Subdivisions", "Save External..."]);
        assert_eq!(labels(4), ["Quality", "UV Smooth", "Boundary Smooth", "Use Creases", "Use Custom Normals"]);
    }

    #[test]
    fn enabled_and_active_follow_the_draw_code() {
        let mut m = MultiresSettings::default();
        let s = m.sections(false, true, false);
        assert!(!s[0].rows[3].enabled); // Sculpt Base Mesh locked outside sculpt mode
        assert!(s[1].rows.iter().all(|r| !r.enabled)); // Edit Mode disables operators
        assert!(m.sections(true, false, false)[0].rows[3].enabled);
        m.levels.totlvl = 1;
        let s = m.sections(false, false, false);
        assert_eq!(s[3].rows.len(), 1); // Rebuild Subdivisions only at totlvl 0
        assert!(!s[4].rows[0].active && s[4].rows[1].active && !s[4].rows[3].active);
        assert!(m.sections(false, false, true)[3].rows.iter().any(|r| r.label == "Pack External"));
    }

    #[test]
    fn subdivide_increments_totlvl_through_the_grid_subdivide() {
        let cube = Mesh::cube(2.0);
        let mut m = MultiresSettings::default();
        m.subdivide(&cube, SubdivideMode::Linear, false);
        assert_eq!((m.levels.totlvl, m.levels.lvl, m.grids.len(), m.grids[0].level()), (1, 1, 24, 1));
        m.subdivide(&cube, SubdivideMode::CatmullClark, false);
        assert_eq!((m.levels.totlvl, m.grids[0].level()), (2, 2));
    }

    #[test]
    fn delete_higher_keeps_the_viewport_level() {
        let cube = Mesh::cube(2.0);
        let mut m = MultiresSettings::default();
        for _ in 0..3 {
            m.subdivide(&cube, SubdivideMode::Linear, false);
        }
        m.levels.set_level(1);
        m.delete_higher();
        assert_eq!((m.levels.totlvl, m.levels.sculptlvl, m.levels.renderlvl), (1, 1, 1));
        assert_eq!(m.grids[0].level(), 1);
    }
}

#[cfg(test)]
mod modifier_tests {
    use super::*;

    #[test]
    fn modifier_shows_the_viewport_level_and_zero_layers_equal_plain_subdivision() {
        let cube = Mesh::cube(2.0);
        let mut m = MultiresModifier::new(24);
        assert_eq!(m.apply(&cube).verts, cube.verts);
        m.subdivide(SubdivideMode::CatmullClark, false);
        m.subdivide(SubdivideMode::CatmullClark, false);
        assert_eq!(m.apply(&cube).verts, cube.subdivided(2).verts);
        m.settings.levels.set_level(1);
        assert_eq!(m.apply(&cube).verts, cube.subdivided(1).verts);
    }

    #[test]
    fn topology_mismatch_passes_the_mesh_through() {
        let cube = Mesh::cube(2.0);
        let mut m = MultiresModifier::new(24);
        m.subdivide(SubdivideMode::Linear, false);
        let other = cube.subdivided(1);
        assert_eq!(m.apply(&other).verts, other.verts);
    }
}
