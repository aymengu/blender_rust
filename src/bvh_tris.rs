//! BVH over triangles for ray picking, after `BKE_bvhtree_from_mesh_get` (`blenkernel/intern/bvhutils.cc`):
//! a binary tree built by median split on the longest axis, queried with a ray callback that keeps
//! the nearest hit (`mesh_corner_tris_raycast`). Deviation: a plain binary tree, not `BLI_bvhtree`'s k-DOP.

#![allow(dead_code)]

use crate::pbvh_search::{isect_ray_aabb, ray_aabb_precalc};

type V3 = [f32; 3];

const LEAF_SIZE: usize = 4;

#[derive(Clone, Copy, Debug)]
struct Node {
    min: V3,
    max: V3,
    /// Leaf: first index into `order`; inner: index of the left child (right is `left + 1`).
    start: u32,
    /// Leaf: triangle count; inner: 0.
    count: u32,
}

pub struct TriBvh {
    tris: Vec<[V3; 3]>,
    order: Vec<u32>,
    nodes: Vec<Node>,
}

fn bounds(tris: &[[V3; 3]], ids: &[u32]) -> (V3, V3) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &i in ids {
        for v in &tris[i as usize] {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
    }
    (lo, hi)
}

impl TriBvh {
    pub fn build(tris: Vec<[V3; 3]>) -> TriBvh {
        let mut order: Vec<u32> = (0..tris.len() as u32).collect();
        let mut nodes = Vec::new();
        if !tris.is_empty() {
            let n = order.len();
            Self::split(&tris, &mut order, &mut nodes, 0, n);
        }
        TriBvh { tris, order, nodes }
    }

    fn split(tris: &[[V3; 3]], order: &mut [u32], nodes: &mut Vec<Node>, lo: usize, hi: usize) -> usize {
        let (min, max) = bounds(tris, &order[lo..hi]);
        let at = nodes.len();
        nodes.push(Node { min, max, start: lo as u32, count: (hi - lo) as u32 });
        if hi - lo <= LEAF_SIZE {
            return at;
        }
        let ext = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        let centre = |i: u32| tris[i as usize].iter().map(|v| v[axis]).sum::<f32>();
        let mid = (hi - lo) / 2;
        order[lo..hi].select_nth_unstable_by(mid, |&a, &b| centre(a).total_cmp(&centre(b)));
        let left = Self::split(tris, order, nodes, lo, lo + mid);
        Self::split(tris, order, nodes, lo + mid, hi);
        nodes[at].start = left as u32;
        nodes[at].count = 0;
        at
    }

    /// Nearest triangle hit by the ray: `(triangle index, distance along dir)`.
    pub fn raycast(&self, origin: V3, dir: V3) -> Option<(usize, f32)> {
        if self.nodes.is_empty() {
            return None;
        }
        let pre = ray_aabb_precalc(origin, dir);
        let mut best: Option<(usize, f32)> = None;
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let n = self.nodes[ni];
            match isect_ray_aabb(&pre, n.min, n.max) {
                Some(t) if best.map_or(true, |(_, b)| t <= b) => {}
                _ => continue,
            }
            if n.count == 0 {
                /* The right child is the node after the whole left subtree: find it by the stored order. */
                stack.push(self.right_of(ni));
                stack.push(n.start as usize);
                continue;
            }
            for &i in &self.order[n.start as usize..(n.start + n.count) as usize] {
                let [a, b, c] = self.tris[i as usize];
                if let Some(t) = crate::scene::ray_triangle(origin, dir, a, b, c) {
                    if best.map_or(true, |(_, bt)| t < bt) {
                        best = Some((i as usize, t));
                    }
                }
            }
        }
        best
    }

    fn right_of(&self, ni: usize) -> usize {
        let left = self.nodes[ni].start as usize;
        left + self.subtree_len(left)
    }

    fn subtree_len(&self, ni: usize) -> usize {
        let n = self.nodes[ni];
        if n.count != 0 {
            1
        } else {
            let l = n.start as usize;
            let ll = self.subtree_len(l);
            1 + ll + self.subtree_len(l + ll)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    }

    fn random_tris(n: usize, seed: &mut u32) -> Vec<[V3; 3]> {
        (0..n)
            .map(|_| {
                let c = [rng(seed) * 20.0 - 10.0, rng(seed) * 20.0 - 10.0, rng(seed) * 20.0 - 10.0];
                std::array::from_fn(|_| [c[0] + (rng(seed) - 0.5) * 3.0, c[1] + (rng(seed) - 0.5) * 3.0, c[2] + (rng(seed) - 0.5) * 3.0])
            })
            .collect()
    }

    #[test]
    fn raycast_matches_brute_force() {
        let mut seed = 7;
        let tris = random_tris(500, &mut seed);
        let bvh = TriBvh::build(tris.clone());
        let mut hits = 0;
        for _ in 0..300 {
            let o = [rng(&mut seed) * 30.0 - 15.0, rng(&mut seed) * 30.0 - 15.0, rng(&mut seed) * 30.0 - 15.0];
            let to = [rng(&mut seed) * 20.0 - 10.0, rng(&mut seed) * 20.0 - 10.0, rng(&mut seed) * 20.0 - 10.0];
            let d = [to[0] - o[0], to[1] - o[1], to[2] - o[2]];
            let brute = tris
                .iter()
                .enumerate()
                .filter_map(|(i, t)| crate::scene::ray_triangle(o, d, t[0], t[1], t[2]).map(|h| (i, h)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let got = bvh.raycast(o, d);
            assert_eq!(got.map(|g| g.0), brute.map(|g| g.0));
            if let (Some(g), Some(b)) = (got, brute) {
                assert!((g.1 - b.1).abs() < 1e-4);
                hits += 1;
            }
        }
        assert!(hits > 20, "hits {hits}");
    }

    #[test]
    fn empty_and_miss() {
        assert!(TriBvh::build(Vec::new()).raycast([0.0; 3], [0.0, 0.0, 1.0]).is_none());
        let t = TriBvh::build(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
        assert!(t.raycast([5.0, 5.0, 1.0], [0.0, 0.0, -1.0]).is_none());
        assert!(t.raycast([0.2, 0.2, 1.0], [0.0, 0.0, -1.0]).is_some());
    }
}
