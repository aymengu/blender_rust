//! A sculpt stroke on a Multires level (`SubdivCCG` role, subdiv_ccg.cc): the stroke's new vertex positions at
//! the stored top level are written into the grids of the active layer for the base faces it touched only, and
//! only the chunks of those faces are re-evaluated (`ChunkedEval`), so the cost follows the stroke, not the mesh.
//! The other layers are unchanged: the active layer takes the difference to what they already give.

use crate::multires_chunks::ChunkedEval;
use crate::multires_layers::LayerStack;
use std::borrow::Cow;

/// What a stroke touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touched {
    pub chunks: Vec<usize>,
    /// Vertex writes of the re-evaluation.
    pub writes: usize,
}

/// For every vertex of the level, the grid points `(corner, index)` that hold it. Grids of neighbouring faces
/// share their boundary vertices, so a stroke writes all of them (`BKE_subdiv_ccg_average_stitch_faces` role).
/// Built once per evaluated level (CSR layout).
#[derive(Clone)]
pub struct Sharing {
    start: Vec<u32>,
    points: Vec<(u32, u32)>,
}

impl Sharing {
    pub fn new(eval: &ChunkedEval) -> Sharing {
        let side = crate::multires_mdisps::SIDE_TOT[eval.level()];
        let per = eval.quads_per_corner();
        let corners = eval.plain().faces.len() / per;
        let mut start = vec![0u32; eval.verts.len() + 1];
        let each = |f: &mut dyn FnMut(usize, u32, u32)| {
            for c in 0..corners {
                for k in 0..per {
                    let face = &eval.plain().faces[c * per + k];
                    for (i, xy) in eval.template_quad(k).iter().enumerate() {
                        f(face[i] as usize, c as u32, (xy[1] * side + xy[0]) as u32);
                    }
                }
            }
        };
        each(&mut |_, _, _| {});
        let mut seen: std::collections::HashSet<(usize, u32, u32)> = Default::default();
        let mut list: Vec<(usize, u32, u32)> = Vec::new();
        each(&mut |v, c, i| {
            if seen.insert((v, c, i)) {
                list.push((v, c, i));
            }
        });
        for &(v, _, _) in &list {
            start[v + 1] += 1;
        }
        for i in 0..eval.verts.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut points = vec![(0, 0); list.len()];
        for (v, c, i) in list {
            points[fill[v] as usize] = (c, i);
            fill[v] += 1;
        }
        Sharing { start, points }
    }

    /// The corner grids that hold vertex `v`.
    pub fn corners_of(&self, v: usize) -> impl Iterator<Item = usize> + '_ {
        self.of(v).iter().map(|&(c, _)| c as usize)
    }

    pub fn of(&self, v: usize) -> &[(u32, u32)] {
        &self.points[self.start[v] as usize..self.start[v + 1] as usize]
    }
}

/// Applies `positions` (vertex positions at the top level, indexed like `eval.verts`) for the vertices of the
/// grids of `faces`. `None` when the layers are not at the evaluated level, `positions` has the wrong size,
/// or the active layer is hidden or has strength 0 (it could not show the stroke).
pub fn stroke(stack: &mut LayerStack, eval: &mut ChunkedEval, sharing: &Sharing, faces: &[usize], positions: &[[f32; 3]]) -> Option<Touched> {
    let top = stack.top_level();
    let strength = stack.layers.get(stack.active)?.strength;
    if top == 0 || top != eval.level() || positions.len() != eval.verts.len() || !stack.layers[stack.active].visible || strength == 0.0 {
        return None;
    }
    let active = stack.active;
    let per = eval.quads_per_corner();
    let mut verts: Vec<usize> = faces.iter().flat_map(|&f| eval.corners_of_face(f)).flat_map(|c| (0..per).flat_map(move |k| c * per + k..c * per + k + 1)).flat_map(|q| eval.plain().faces[q].iter().map(|&v| v as usize).collect::<Vec<_>>()).collect();
    verts.sort_unstable();
    verts.dedup();
    let mut corners = Vec::new();
    for &v in &verts {
        let p = eval.plain().verts[v];
        let w = positions[v];
        for &(c, idx) in sharing.of(v) {
            let (c, idx) = (c as usize, idx as usize);
            let mut d = [w[0] - p[0], w[1] - p[1], w[2] - p[2]];
            for (i, l) in stack.layers.iter().enumerate() {
                if i != active && l.visible && l.strength != 0.0 {
                    let g = l.grids[c].disps[idx];
                    for a in 0..3 {
                        d[a] -= g[a] * l.strength;
                    }
                }
            }
            stack.layers[active].grids[c].disps[idx] = [d[0] / strength, d[1] / strength, d[2] / strength];
            corners.push(c);
        }
    }
    corners.sort_unstable();
    corners.dedup();
    let affected: Vec<usize> = corners.iter().map(|&c| eval.face_of_corner(c)).collect();
    let chunks = eval.chunks_for_faces(&affected);
    let st: &LayerStack = stack;
    let writes = eval.update_chunks_by(top, &|c| Cow::Owned(st.final_grid(c)), &chunks);
    Some(Touched { chunks, writes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;

    fn setup() -> (Mesh, LayerStack, ChunkedEval) {
        let base = Mesh::grid(4, 4, 2.0);
        let mut s = LayerStack::new(base.faces.iter().map(|f| f.len()).sum());
        s.add_level();
        s.add_level();
        s.add_layer("Detail");
        s.active = 0;
        let eval = ChunkedEval::new(&base, 2, 4);
        (base, s, eval)
    }

    fn lift_face_vertices(eval: &ChunkedEval, base: &Mesh, face: usize, dz: f32) -> Vec<[f32; 3]> {
        let mut pos = eval.verts.clone();
        let per = eval.quads_per_corner();
        for c in eval.corners_of_face(face) {
            for k in 0..per {
                for &v in &eval.plain().faces[c * per + k] {
                    pos[v as usize][2] += dz;
                }
            }
        }
        let _ = base;
        pos
    }

    #[test]
    fn a_stroke_on_one_face_updates_only_the_chunks_it_touches_and_the_active_layer() {
        let (base, mut s, mut eval) = setup();
        let before = eval.verts.clone();
        let layer1 = s.layers[1].clone();
        let far = eval.corners_of_face(15).start;
        let far_grid = s.layers[0].grids[far].clone();
        let sh = Sharing::new(&eval);
        let pos = lift_face_vertices(&eval, &base, 0, 0.1);
        let t = stroke(&mut s, &mut eval, &sh, &[0], &pos).unwrap();
        assert_eq!(t.chunks, vec![0, 1], "face 0 and the face below it that shares an edge");
        assert!(t.chunks.len() < eval.chunk_count() && t.writes > 0);
        assert_eq!(s.layers[1], layer1, "only the active layer changes");
        assert_eq!(s.layers[0].grids[far], far_grid, "a far face keeps its grids");
        let per = eval.quads_per_corner();
        let touched: std::collections::HashSet<u32> = t
            .chunks
            .iter()
            .flat_map(|&ch| (ch * 4..((ch + 1) * 4).min(16)).flat_map(|f| eval.corners_of_face(f)))
            .flat_map(|c| (0..per).flat_map(move |k| c * per + k..c * per + k + 1))
            .flat_map(|q| eval.plain().faces[q].clone())
            .collect();
        let changed: Vec<usize> = (0..before.len()).filter(|&i| before[i] != eval.verts[i]).collect();
        assert!(!changed.is_empty() && changed.iter().all(|&i| touched.contains(&(i as u32))));
        assert!(changed.len() < before.len() / 2);
    }

    #[test]
    fn the_result_equals_a_full_evaluation_with_other_layers_kept() {
        let (base, mut s, mut eval) = setup();
        s.layers[1].grids[5].disps[3] = [0.0, 0.0, 0.2];
        s.layers[1].strength = 0.5;
        eval.update_all(&s.final_grids());
        let sh = Sharing::new(&eval);
        let pos = lift_face_vertices(&eval, &base, 5, -0.07);
        stroke(&mut s, &mut eval, &sh, &[5], &pos).unwrap();
        let full = s.evaluate(&base, 2).verts;
        for (a, b) in eval.verts.iter().zip(&full) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-5));
        }
        for v in eval.plain().faces[eval.corners_of_face(5).start * eval.quads_per_corner()].iter() {
            assert!((eval.verts[*v as usize][2] - pos[*v as usize][2]).abs() < 1e-5);
        }
    }

    #[test]
    fn hidden_or_zero_strength_active_layer_and_wrong_sizes_are_rejected() {
        let (base, mut s, mut eval) = setup();
        let sh = Sharing::new(&eval);
        let pos = lift_face_vertices(&eval, &base, 0, 0.1);
        assert!(stroke(&mut s, &mut eval, &sh, &[0], &pos[1..]).is_none());
        s.layers[0].visible = false;
        assert!(stroke(&mut s, &mut eval, &sh, &[0], &pos).is_none());
        s.layers[0].visible = true;
        s.layers[0].strength = 0.0;
        assert!(stroke(&mut s, &mut eval, &sh, &[0], &pos).is_none());
    }
}
