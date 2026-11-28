//! Grid transfer of Rebuild Subdivisions (`multiresModifier_rebuild_subdiv`, `multires_unsubdivide.cc`;
//! the reshape of `multires_reshape_ccg.cc` / `multires_reshape_vertcos.cc`): after the topology search of
//! `multires_unsubdivide.rs` the dense mesh vertices are mapped onto the vertices of the coarse base
//! subdivided `levels` times, and the grids are filled from those positions so that evaluating the result
//! at the top level gives back the dense shape. Blender maps through its subdiv topology refiner; here the
//! mapping follows the layout of `Mesh::subdivided` (vertices, edge points, face points), finding the edge
//! point of a coarse edge as the common neighbour of its end points in the dense mesh.

use crate::mesh::Mesh;
use crate::multires_layers::LayerStack;
use crate::multires_unsubdivide::{unsubdivide, Unsubdivided};
use std::collections::HashMap;

fn adjacency(m: &Mesh) -> Vec<Vec<u32>> {
    let mut adj = vec![Vec::new(); m.verts.len()];
    for f in &m.faces {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            if !adj[a as usize].contains(&b) {
                adj[a as usize].push(b);
                adj[b as usize].push(a);
            }
        }
    }
    adj
}

/// The only element of `xs` (None when there is none or several).
fn single(xs: impl Iterator<Item = u32>) -> Option<u32> {
    let mut it = xs;
    let first = it.next()?;
    it.next().map_or(Some(first), |_| None)
}

/// For `fine = coarse.subdivided(1)`: the vertex of `dense` of every fine vertex, given the dense vertex of
/// every coarse vertex.
fn subdivision_map(coarse: &Mesh, coarse_to_dense: &[u32], dense: &Mesh) -> Option<Vec<u32>> {
    let adj = adjacency(dense);
    let mut is_coarse = vec![false; dense.verts.len()];
    coarse_to_dense.iter().for_each(|&d| is_coarse[d as usize] = true);
    let common = |a: u32, b: u32| -> Vec<u32> { adj[a as usize].iter().copied().filter(|n| adj[b as usize].contains(n)).collect() };
    let mut map = coarse_to_dense.to_vec();
    let mut edge_of: HashMap<(u32, u32), u32> = HashMap::new();
    for f in &coarse.faces {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            let k = (a.min(b), a.max(b));
            if !edge_of.contains_key(&k) {
                let e = single(common(coarse_to_dense[a as usize], coarse_to_dense[b as usize]).into_iter())?;
                edge_of.insert(k, e);
                map.push(e); /* first-seen order, like `catmull_clark` */
            }
        }
    }
    for f in &coarse.faces {
        let e = |i: usize| edge_of[&(f[i].min(f[(i + 1) % f.len()]), f[i].max(f[(i + 1) % f.len()]))];
        let centre = single(common(e(0), e(1)).into_iter().filter(|&n| !is_coarse[n as usize]))?;
        map.push(centre);
    }
    Some(map)
}

/// Rebuild Subdivisions: up to `max_levels` levels down; the coarse base mesh and a layer stack (one layer)
/// whose top level reproduces `dense` exactly. `None` when no level is found or the mapping is ambiguous.
pub fn rebuild(dense: &Mesh, max_levels: usize) -> Option<(Mesh, LayerStack)> {
    let mut steps: Vec<Unsubdivided> = Vec::new();
    let mut cur = dense.clone();
    while steps.len() < max_levels {
        let Some(u) = unsubdivide(&cur) else { break };
        cur = u.base.clone();
        steps.push(u);
    }
    let levels = steps.len();
    if levels == 0 {
        return None;
    }
    let base = cur;
    /* `map[s]`: vertex of the dense mesh of level `levels - k` for vertex `s` of `base` subdivided `k` times. */
    let mut map: Vec<u32> = (0..base.verts.len() as u32).collect();
    let mut sub = base.clone();
    for k in 1..=levels {
        let step = &steps[levels - k];
        let target = if levels - k == 0 { dense } else { &steps[levels - k - 1].base };
        let to_target: Vec<u32> = map.iter().map(|&m| step.source[m as usize]).collect();
        map = subdivision_map(&sub, &to_target, target)?;
        sub = sub.subdivided(1);
    }
    let positions: Vec<[f32; 3]> = map.iter().map(|&m| dense.verts[m as usize]).collect();
    let grids = crate::multires_evaluate::deltas_from_vertcos(&base, levels, &positions)?;
    Some((base, LayerStack::from_grids(levels, grids)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bump(m: &mut Mesh) {
        for (i, v) in m.verts.iter_mut().enumerate() {
            v[2] += 0.05 * ((i * 7 % 11) as f32 - 5.0);
        }
    }

    fn close(a: &Mesh, b: &Mesh) {
        assert_eq!((a.verts.len(), a.faces.len()), (b.verts.len(), b.faces.len()));
        for (p, q) in a.verts.iter().zip(&b.verts) {
            assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-4), "{p:?} != {q:?}");
        }
    }

    #[test]
    fn rebuilt_grid_evaluates_to_the_displaced_dense_shape() {
        let mut dense = Mesh::grid(3, 3, 2.0).subdivided(2);
        bump(&mut dense);
        let (base, stack) = rebuild(&dense, 8).expect("rebuild");
        assert!(stack.top_level() >= 2);
        close(&stack.evaluate(&base, stack.top_level()), &dense);
    }

    #[test]
    fn rebuilt_cube_keeps_the_shape_and_one_level_limit_works() {
        let mut dense = Mesh::cube(2.0).subdivided(2);
        bump(&mut dense);
        let (base, stack) = rebuild(&dense, 8).expect("rebuild");
        close(&stack.evaluate(&base, stack.top_level()), &dense);
        let (b1, s1) = rebuild(&dense, 1).unwrap();
        assert_eq!(s1.top_level(), 1);
        close(&s1.evaluate(&b1, 1), &dense);
        assert!(rebuild(&Mesh::cube(2.0), 8).is_none());
    }
}
