//! Port of the topology search of `multires_unsubdivide.cc` (`multires_unsubdivide_single_level`): finds the
//! coarser all-quad base mesh whose Catmull-Clark subdivision has the topology of a dense mesh.
//!
//! Tag the (0,0) vertices of the grids (the face centres of the coarse mesh) by a flood fill over quad
//! diagonals from a pole or a corner of a face (`unsubdivide_face_center_vertex_tag`), validate the tags
//! (`unsubdivide_is_center_vertex_tag_valid`), then build the coarse faces. Blender gets the coarse mesh by
//! dissolving the centre vertices and then the edge-midpoint vertices; here each coarse face is built directly
//! from the diagonal vertices around its centre, which is the same result. Grid data transfer (the
//! displacement of the dense shape) is not part of this module.

use crate::mesh::Mesh;
use std::collections::{HashSet, VecDeque};

/// A coarser level: `base` is the new mesh, `source[i]` the vertex of the dense mesh that new vertex `i` keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsubdivided {
    pub base: Mesh,
    pub source: Vec<u32>,
}

struct Topo {
    nv: usize,
    verts_faces: Vec<Vec<usize>>,
    neighbors: Vec<Vec<u32>>,
    edges: HashSet<(u32, u32)>,
    boundary: Vec<bool>,
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl Topo {
    fn new(m: &Mesh) -> Topo {
        let nv = m.verts.len();
        let mut verts_faces = vec![Vec::new(); nv];
        let mut edge_faces: std::collections::HashMap<(u32, u32), u32> = Default::default();
        for (fi, f) in m.faces.iter().enumerate() {
            for (k, &v) in f.iter().enumerate() {
                verts_faces[v as usize].push(fi);
                *edge_faces.entry(key(v, f[(k + 1) % f.len()])).or_default() += 1;
            }
        }
        let mut neighbors = vec![Vec::new(); nv];
        let mut boundary = vec![false; nv];
        for (&(a, b), &n) in &edge_faces {
            neighbors[a as usize].push(b);
            neighbors[b as usize].push(a);
            if n != 2 {
                boundary[a as usize] = true;
                boundary[b as usize] = true;
            }
        }
        Topo { nv, verts_faces, neighbors, edges: edge_faces.keys().copied().collect(), boundary }
    }

    fn diagonal(&self, a: u32, b: u32) -> bool {
        !self.edges.contains(&key(a, b))
    }

    fn valence(&self, v: usize) -> usize {
        self.neighbors[v].len()
    }

    fn is_pole_three(&self, v: usize) -> bool {
        !self.boundary[v] && self.valence(v) == 3
    }

    fn is_pole(&self, v: usize) -> bool {
        !self.boundary[v] && (self.valence(v) == 3 || self.valence(v) > 4)
    }
}

/// `unsubdivide_init_elem_ids`: a component id per vertex.
fn element_ids(t: &Topo) -> (Vec<usize>, usize) {
    let mut id = vec![usize::MAX; t.nv];
    let mut count = 0;
    for s in 0..t.nv {
        if id[s] != usize::MAX {
            continue;
        }
        id[s] = count;
        let mut q = VecDeque::from([s]);
        while let Some(v) = q.pop_front() {
            for &n in &t.neighbors[v] {
                if id[n as usize] == usize::MAX {
                    id[n as usize] = count;
                    q.push_back(n as usize);
                }
            }
        }
        count += 1;
    }
    (id, count)
}

/// Vertices of the faces around `v` that are diagonal to it.
fn diagonals(m: &Mesh, t: &Topo, v: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for &f in &t.verts_faces[v as usize] {
        for &n in &m.faces[f] {
            if n != v && t.diagonal(n, v) {
                out.push(n);
            }
        }
    }
    out
}

/// `unsubdivide_face_center_vertex_tag`.
fn tag_from(m: &Mesh, t: &Topo, initial: u32, tag: &mut [bool]) {
    let mut visited = vec![false; t.nv];
    let mut queue = VecDeque::new();
    for n in diagonals(m, t, initial) {
        queue.push_back(n);
        visited[n as usize] = true;
        tag[n as usize] = true;
    }
    while let Some(from) = queue.pop_front() {
        for d in diagonals(m, t, from) {
            for n in diagonals(m, t, d) {
                if !visited[n as usize] {
                    queue.push_back(n);
                    visited[n as usize] = true;
                    tag[n as usize] = true;
                }
            }
        }
    }
}

/// `unsubdivide_is_center_vertex_tag_valid` for the vertices of component `elem`.
fn tags_valid(m: &Mesh, t: &Topo, ids: &[usize], elem: usize, tag: &[bool]) -> bool {
    let around = |v: usize| -> Vec<u32> { t.verts_faces[v].iter().flat_map(|&f| m.faces[f].iter().copied()).filter(|&n| n as usize != v).collect() };
    for v in (0..t.nv).filter(|&v| ids[v] == elem) {
        if tag[v] && (t.boundary[v] || around(v).iter().any(|&n| tag[n as usize])) {
            return false;
        }
        if t.boundary[v] && !around(v).iter().any(|&n| tag[n as usize]) {
            return false;
        }
    }
    true
}

/// `unsubdivide_tag_disconnected_mesh_element`.
fn tag_element(m: &Mesh, t: &Topo, ids: &[usize], elem: usize, tag: &mut [bool]) -> bool {
    let mut initial = Vec::new();
    let in_elem = |v: usize| ids[v] == elem;
    let pole = (0..t.nv).find(|&v| in_elem(v) && t.is_pole_three(v)).or_else(|| (0..t.nv).filter(|&v| in_elem(v) && t.is_pole(v)).last());
    initial.extend(pole.map(|v| v as u32));
    if let Some(f) = m.faces.iter().find(|f| f.iter().any(|&v| in_elem(v as usize))) {
        initial.extend(f.iter().copied());
    }
    for iv in initial {
        tag_from(m, t, iv, tag);
        if tags_valid(m, t, ids, elem, tag) {
            return true;
        }
        for v in (0..t.nv).filter(|&v| in_elem(v)) {
            tag[v] = false;
        }
    }
    false
}

/// `multires_unsubdivide_single_level`: the base mesh one subdivision level down, if the mesh has one.
pub fn unsubdivide(m: &Mesh) -> Option<Unsubdivided> {
    if m.faces.len() < 3 || m.faces.iter().any(|f| f.len() != 4) {
        return None;
    }
    let t = Topo::new(m);
    if (0..t.nv).any(|v| t.verts_faces[v].is_empty()) {
        return None;
    }
    let (ids, count) = element_ids(&t);
    let mut tag = vec![false; t.nv];
    for e in 0..count {
        if !tag_element(m, &t, &ids, e, &mut tag) {
            return None;
        }
    }
    /* Coarse vertices: not a centre and not an edge midpoint (a neighbour of a centre). */
    let mut dissolved = tag.clone();
    for v in (0..t.nv).filter(|&v| tag[v]) {
        for &n in &t.neighbors[v] {
            dissolved[n as usize] = true;
        }
    }
    let mut remap = vec![u32::MAX; t.nv];
    let mut source = Vec::new();
    for v in (0..t.nv).filter(|&v| !dissolved[v]) {
        remap[v] = source.len() as u32;
        source.push(v as u32);
    }
    let mut used = 0;
    let mut faces = Vec::new();
    for c in (0..t.nv).filter(|&v| tag[v]) {
        let around = &t.verts_faces[c];
        /* Quad as `c -> a -> d -> b`. */
        let parts = |f: usize| {
            let q = &m.faces[f];
            let i = q.iter().position(|&v| v as usize == c).unwrap();
            (q[(i + 1) % 4], q[(i + 2) % 4], q[(i + 3) % 4])
        };
        let mut face = Vec::new();
        let mut f = around[0];
        for _ in 0..around.len() {
            let (_, d, b) = parts(f);
            face.push(remap[d as usize]);
            let Some(&next) = around.iter().find(|&&g| parts(g).0 == b) else { return None };
            f = next;
        }
        if f != around[0] || face.contains(&u32::MAX) {
            return None;
        }
        used += around.len();
        faces.push(face);
    }
    if used != m.faces.len() {
        return None;
    }
    let verts = source.iter().map(|&s| m.verts[s as usize]).collect();
    Some(Unsubdivided { base: Mesh { verts, faces }, source })
}

/// `multiresModifier_rebuild_subdiv`'s topology loop: up to `max_levels` levels down; returns the number of
/// levels found and the coarsest mesh (`None` when not even one level exists).
pub fn rebuild_levels(m: &Mesh, max_levels: usize) -> Option<(usize, Mesh)> {
    let mut cur = unsubdivide(m)?;
    let mut levels = 1;
    while levels < max_levels {
        match unsubdivide(&cur.base) {
            Some(next) => {
                cur = next;
                levels += 1;
            }
            None => break,
        }
    }
    Some((levels, cur.base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face_sizes(m: &Mesh) -> (usize, usize) {
        (m.verts.len(), m.faces.len())
    }

    #[test]
    fn a_subdivided_grid_unsubdivides_to_the_original_topology() {
        let grid = Mesh::grid(3, 3, 2.0);
        let dense = grid.subdivided(2);
        let (levels, base) = rebuild_levels(&dense, 8).expect("solution");
        assert!(levels >= 2);
        let one = unsubdivide(&dense).unwrap();
        assert_eq!(face_sizes(&one.base), face_sizes(&grid.subdivided(1)));
        let two = unsubdivide(&one.base).unwrap();
        assert_eq!(face_sizes(&two.base), face_sizes(&grid));
        assert!(face_sizes(&base).1 <= grid.faces.len());
    }

    #[test]
    fn a_subdivided_cube_with_poles_unsubdivides_to_the_cube() {
        let cube = Mesh::cube(2.0);
        let dense = cube.subdivided(2);
        let one = unsubdivide(&dense).unwrap();
        assert_eq!(face_sizes(&one.base), face_sizes(&cube.subdivided(1)));
        let two = unsubdivide(&one.base).unwrap();
        assert_eq!(face_sizes(&two.base), face_sizes(&cube));
        /* The kept vertices keep their dense positions: the cube corners moved by the smoothing. */
        assert!(two.source.iter().all(|&s| (s as usize) < dense.verts.len()));
        let (levels, base) = rebuild_levels(&dense, 1).unwrap();
        assert_eq!((levels, face_sizes(&base)), (1, face_sizes(&cube.subdivided(1))));
    }

    #[test]
    fn meshes_without_a_solution_are_rejected() {
        assert!(unsubdivide(&Mesh::cube(2.0)).is_none(), "one level of 6 quads is not a subdivision");
        assert!(unsubdivide(&Mesh::plane(1.0)).is_none(), "fewer than 3 faces");
        let tri = Mesh { verts: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], faces: vec![vec![0, 1, 2]; 3] };
        assert!(unsubdivide(&tri).is_none(), "not all quads");
    }
}
