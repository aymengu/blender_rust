//! The operators behind the Multires panel buttons (`object_multires_modifier.cc`, `multires_reshape.cc`),
//! acting on a `MultiresModifier` and the base mesh of the object. The caller pushes the undo step.
//! Deviations: Reshape below the top level keeps the top level detail through `multires_reshape_smooth.rs`; with several layers the
//! active layer takes the change so the shape at the top level is reproduced exactly and the other layers stay.
//! Apply Base reads the new base positions from the top level vertices (`multires_reshape_apply_base_update_mesh_coords`
//! reads the limit surface at grid corner (1,1); this port evaluates plain subdivision levels).

use crate::mesh::Mesh;
use crate::multires_reshape::apply_base_refit_base_mesh;
use crate::multires_reshape_smooth::smooth_with_details;
use crate::multires_settings::{Action, MultiresModifier};

/// What stopped an operator (the `BKE_report` messages of the operators).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// "Reshape can work only with higher levels of subdivisions".
    LevelZero,
    /// "Second selected mesh object required to copy shape from".
    NoSecondObject,
    /// "Objects do not have the same number of vertices".
    VertexCount,
    /// The active layer is hidden or has strength 0, so it cannot take the change.
    ActiveLayerHidden,
    /// "No valid subdivisions found to rebuild a lower level" (`multiresModifier_rebuild_subdiv` returned 0).
    NoLowerLevel,
    /// Not an operator of the data model (Unsubdivide, external files).
    Unsupported,
}

/// `multires_higher_levels_delete_exec`: drops every level above the viewport level (or sculpt level in sculpt mode).
pub fn delete_higher(m: &mut MultiresModifier, sculpt_mode: bool) {
    let keep = (if sculpt_mode { m.settings.levels.sculptlvl } else { m.settings.levels.lvl }).max(0);
    m.layers.delete_levels_above(keep as usize);
    m.settings.levels.set_tot_level(keep, sculpt_mode);
}

/// `multires_reshape_exec`: the shape of `second` (its vertex positions at the top level) becomes the shape of
/// the modifier. `second` is `None` when no other mesh object is selected.
pub fn reshape(m: &mut MultiresModifier, base: &Mesh, second: Option<&[[f32; 3]]>) -> Result<(), Error> {
    if m.settings.levels.lvl == 0 {
        return Err(Error::LevelZero);
    }
    let positions = second.ok_or(Error::NoSecondObject)?;
    let top = m.layers.top_level();
    /* `multires_reshape_context`: the reshape level is the viewport level; below the top level the detail of the
    top level is kept (`multires_reshape_smooth_object_grids_with_details`). */
    let level = (m.settings.levels.lvl.max(1) as usize).min(top);
    let orig_r = m.layers.evaluate(base, level).verts;
    if positions.len() != orig_r.len() {
        return Err(Error::VertexCount);
    }
    let wanted = if level < top {
        let orig_top = m.layers.evaluate(base, top).verts;
        smooth_with_details(base, level, top, &orig_r, positions, &orig_top).ok_or(Error::VertexCount)?
    } else {
        positions.to_vec()
    };
    if m.layers.sculpt_into_active(base, &wanted) { Ok(()) } else { Err(Error::ActiveLayerHidden) }
}

/// `multiresModifier_base_apply`: the base vertices move to where the top level has them (`Conform Base`), then
/// with `heuristic` (`Apply Base`) are refitted so the subdivision lands there; the layers keep the top level shape.
pub fn apply_base(m: &mut MultiresModifier, base: &mut Mesh, heuristic: bool) -> Result<(), Error> {
    let top = m.layers.top_level();
    if top == 0 {
        return Ok(());
    }
    let wanted = m.layers.evaluate(base, top).verts;
    let mut new_base = base.clone();
    new_base.verts.copy_from_slice(&wanted[..base.verts.len()]);
    if heuristic {
        apply_base_refit_base_mesh(&mut new_base);
    }
    let mut layers = m.layers.clone();
    if !layers.sculpt_into_active(&new_base, &wanted) {
        return Err(Error::ActiveLayerHidden);
    }
    m.layers = layers;
    *base = new_base;
    Ok(())
}

/// `multiresModifier_rebuild_subdiv`: only with `totlvl == 0`; the mesh `base` is searched for subdivision levels
/// (`MAX_REBUILD_LEVELS` deep), replaced by the coarse mesh, and the layers get the detail of the dense shape.
pub fn rebuild_subdiv(m: &mut MultiresModifier, base: &mut Mesh, sculpt_mode: bool) -> Result<(), Error> {
    const MAX_REBUILD_LEVELS: usize = 16;
    if m.layers.top_level() != 0 {
        return Err(Error::NoLowerLevel);
    }
    let (coarse, stack) = crate::multires_rebuild::rebuild(base, MAX_REBUILD_LEVELS).ok_or(Error::NoLowerLevel)?;
    m.settings.levels.set_tot_level(stack.top_level() as i32, sculpt_mode);
    m.layers = stack;
    *base = coarse;
    Ok(())
}

/// Runs a panel button. `second` is the evaluated vertex positions of the other selected mesh (Reshape).
pub fn run(m: &mut MultiresModifier, base: &mut Mesh, action: Action, sculpt_mode: bool, second: Option<&[[f32; 3]]>) -> Result<(), Error> {
    match action {
        Action::Subdivide(mode) => {
            m.subdivide(mode, sculpt_mode);
            Ok(())
        }
        Action::DeleteHigher => {
            delete_higher(m, sculpt_mode);
            Ok(())
        }
        Action::Reshape => reshape(m, base, second),
        Action::ApplyBase { heuristic } => apply_base(m, base, heuristic),
        Action::RebuildSubdiv => rebuild_subdiv(m, base, sculpt_mode),
        Action::Unsubdivide | Action::SaveExternal => Err(Error::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multires_settings::SubdivideMode::CatmullClark;

    #[test]
    fn rebuild_subdiv_on_a_dense_mesh_gives_levels_and_evaluates_to_it() {
        let mut dense = Mesh::cube(2.0).subdivided(2);
        for (i, v) in dense.verts.iter_mut().enumerate() {
            v[2] += 0.05 * ((i * 7 % 11) as f32 - 5.0);
        }
        let mut base = dense.clone();
        let mut m = MultiresModifier::new(base.faces.iter().map(|f| f.len()).sum());
        run(&mut m, &mut base, Action::RebuildSubdiv, false, None).unwrap();
        assert!(m.settings.levels.totlvl >= 1);
        let out = m.layers.evaluate(&base, m.layers.top_level());
        assert_eq!(out.verts.len(), dense.verts.len());
        assert!(out.verts.iter().zip(&dense.verts).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)));
        assert_eq!(run(&mut m, &mut base, Action::RebuildSubdiv, false, None), Err(Error::NoLowerLevel));
        let mut plain = Mesh::cube(2.0);
        let mut m2 = MultiresModifier::new(24);
        assert_eq!(run(&mut m2, &mut plain, Action::RebuildSubdiv, false, None), Err(Error::NoLowerLevel));
    }

    fn two_levels() -> (Mesh, MultiresModifier) {
        let mut base = Mesh::cube(2.0);
        let mut m = MultiresModifier::new(24);
        for _ in 0..2 {
            run(&mut m, &mut base, Action::Subdivide(CatmullClark), false, None).unwrap();
        }
        (base, m)
    }

    #[test]
    fn subdivide_raises_totlvl_and_every_layer() {
        let (_, mut m) = two_levels();
        m.layers.add_layer("Detail");
        assert_eq!((m.settings.levels.totlvl, m.layers.top_level()), (2, 2));
        assert!(m.layers.layers.iter().all(|l| l.grids[0].level() == 2));
    }

    #[test]
    fn delete_higher_keeps_the_viewport_level_in_modifier_and_layers() {
        let (base, mut m) = two_levels();
        m.layers.add_layer("Detail");
        m.settings.levels.set_level(1);
        let at1 = m.layers.evaluate(&base, 1).verts;
        let mut b = base.clone();
        run(&mut m, &mut b, Action::DeleteHigher, false, None).unwrap();
        assert_eq!((m.settings.levels.totlvl, m.layers.top_level()), (1, 1));
        assert!(m.layers.layers.iter().all(|l| l.grids[0].level() == 1));
        assert_eq!(m.layers.evaluate(&base, 1).verts, at1);
    }

    #[test]
    fn reshape_copies_the_shape_and_checks_its_inputs() {
        let (base, mut m) = two_levels();
        let mut want = m.layers.evaluate(&base, 2).verts;
        want[5][2] += 0.3;
        assert_eq!(reshape(&mut m, &base, None), Err(Error::NoSecondObject));
        assert_eq!(reshape(&mut m, &base, Some(&want[1..])), Err(Error::VertexCount));
        m.settings.levels.set_level(0);
        assert_eq!(reshape(&mut m, &base, Some(&want)), Err(Error::LevelZero));
        m.settings.levels.set_level(2);
        assert_eq!(reshape(&mut m, &base, Some(&want)), Ok(()));
        assert_eq!(m.layers.evaluate(&base, 2).verts, want);
    }

    #[test]
    fn reshape_below_the_top_level_keeps_the_detail() {
        let (base, mut m) = two_levels();
        let mut shaped = m.layers.evaluate(&base, 2).verts;
        shaped[7][2] += 0.1;
        reshape(&mut m, &base, Some(&shaped)).unwrap();
        let before = m.layers.evaluate(&base, 2).verts;
        m.settings.levels.set_level(1);
        let mut want = m.layers.evaluate(&base, 1).verts;
        want.iter_mut().for_each(|v| v[2] += 1.0);
        reshape(&mut m, &base, Some(&want)).unwrap();
        let after = m.layers.evaluate(&base, 2).verts;
        assert!(after.iter().zip(&before).all(|(a, b)| (a[2] - b[2] - 1.0).abs() < 1e-3), "lift by 1, detail of the bump kept");
    }

    #[test]
    fn apply_base_keeps_the_top_level_shape_and_moves_the_base() {
        let (mut base, mut m) = two_levels();
        let mut shaped = m.layers.evaluate(&base, 2).verts;
        shaped[0][0] += 0.4;
        reshape(&mut m, &base, Some(&shaped)).unwrap();
        let shape = m.layers.evaluate(&base, 2).verts;
        let before = base.clone();
        apply_base(&mut m, &mut base, false).unwrap();
        assert_eq!(base.verts[0], shape[0], "Conform Base: base vertex at the top level position");
        assert_ne!(base.verts, before.verts);
        let after = m.layers.evaluate(&base, 2).verts;
        assert!(after.iter().zip(&shape).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)));
        let heuristic_base = {
            let (mut b, mut m2) = (before.clone(), m.clone());
            m2.layers = two_levels().1.layers;
            reshape(&mut m2, &b, Some(&shaped)).unwrap();
            apply_base(&mut m2, &mut b, true).unwrap();
            b
        };
        assert_ne!(heuristic_base.verts, base.verts, "Apply Base refits, Conform Base does not");
    }

    #[test]
    fn hidden_active_layer_and_unsupported_buttons_report_errors() {
        let (mut base, mut m) = two_levels();
        m.layers.layers[0].visible = false;
        assert_eq!(apply_base(&mut m, &mut base.clone(), false), Err(Error::ActiveLayerHidden));
        assert_eq!(run(&mut m, &mut base, Action::Unsubdivide, false, None), Err(Error::Unsupported));
    }

    #[test]
    fn apply_base_with_a_moved_base_leaves_the_top_level_surface_in_place() {
        for heuristic in [false, true] {
            let (mut base, mut m) = two_levels();
            m.layers.add_layer("Detail");
            m.layers.layers[1].grids[3].disps[7] = [0.05, -0.02, 0.04];
            base.verts[2][0] += 0.25;
            base.verts[6][2] -= 0.15;
            let shape = m.layers.evaluate(&base, 2).verts;
            apply_base(&mut m, &mut base, heuristic).unwrap();
            let after = m.layers.evaluate(&base, 2).verts;
            assert_eq!(after.len(), shape.len());
            assert!(after.iter().zip(&shape).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)), "heuristic {heuristic}");
        }
    }
}
