use crate::math::Ray;

use super::{IndexedSphere, IndexedTriangle, Node, NodeKind, PrimitiveHit, STACK_CAPACITY};

pub(super) trait Hierarchy {
    fn has_root(&self) -> bool;
    fn node(&self, id: u32) -> Node;
    fn triangle(&self, slot: u32) -> IndexedTriangle;
    fn direct_spheres(&self) -> &[IndexedSphere];
}

#[derive(Clone, Copy, Default)]
struct Pending {
    node: u32,
    entry: f32,
}

// For the CPU trace and shadow paths, share slab ordering, pruning, and leaf
// iteration. The compiler removes closest-hit bookkeeping for an any-hit query.
pub(super) fn walk<const ANY: bool>(
    tree: &impl Hierarchy,
    ray: Ray,
    t_min: f32,
    mut upper: f32,
) -> Option<PrimitiveHit> {
    let mut best = None;
    for IndexedSphere { id, sphere, .. } in tree.direct_spheres().iter().copied() {
        if let Some(geometry) = sphere.intersect(ray, t_min, upper) {
            let hit = PrimitiveHit { id, geometry };
            if ANY {
                return Some(hit);
            }
            update_best(&mut best, &mut upper, hit);
        }
    }
    if !tree.has_root() {
        return best;
    }

    let Some((entry, _)) = tree.node(0).bounds.intersect(ray, t_min, upper) else {
        return best;
    };
    let mut stack = [Pending::default(); STACK_CAPACITY];
    stack[0] = Pending { node: 0, entry };
    let mut pending = 1;
    while pending > 0 {
        pending -= 1;
        let Pending { node, entry } = stack[pending];
        if entry > upper {
            continue;
        }
        match tree.node(node).kind {
            NodeKind::Leaf { start, count } => {
                for slot in start..start + count {
                    let IndexedTriangle { id, triangle, .. } = tree.triangle(slot);
                    if let Some(geometry) = triangle.intersect(ray, t_min, upper) {
                        let hit = PrimitiveHit { id, geometry };
                        if ANY {
                            return Some(hit);
                        }
                        update_best(&mut best, &mut upper, hit);
                    }
                }
            }
            NodeKind::Branch { left, right } => {
                let left = child(tree, left, ray, t_min, upper);
                let right = child(tree, right, ray, t_min, upper);
                match (left, right) {
                    (Some(left), Some(right)) => {
                        let (near, far) = if left.entry <= right.entry {
                            (left, right)
                        } else {
                            (right, left)
                        };
                        push(&mut stack, &mut pending, far);
                        push(&mut stack, &mut pending, near);
                    }
                    (Some(child), None) | (None, Some(child)) => {
                        push(&mut stack, &mut pending, child)
                    }
                    (None, None) => {}
                }
            }
        }
    }
    best
}

#[inline]
fn update_best(best: &mut Option<PrimitiveHit>, upper: &mut f32, hit: PrimitiveHit) {
    if best.is_none_or(|previous| {
        hit.geometry.t < *upper || (hit.geometry.t == *upper && hit.id < previous.id)
    }) {
        *upper = hit.geometry.t;
        *best = Some(hit);
    }
}

#[inline]
fn child(tree: &impl Hierarchy, id: u32, ray: Ray, t_min: f32, upper: f32) -> Option<Pending> {
    tree.node(id)
        .bounds
        .intersect(ray, t_min, upper)
        .map(|(entry, _)| Pending { node: id, entry })
}

#[inline]
fn push(stack: &mut [Pending; STACK_CAPACITY], len: &mut usize, item: Pending) {
    *stack
        .get_mut(*len)
        .expect("validated BVH traversal stack overflow") = item;
    *len += 1;
}
