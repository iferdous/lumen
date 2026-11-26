use crate::geometry::Aabb;

use super::{BuildPrimitive, centroid_bounds};

const BIN_COUNT: usize = 16;
pub(super) const MAX_SAH_LEAF_SIZE: usize = 16;

#[derive(Clone, Copy, Default)]
struct Bin {
    bounds: Option<Aabb>,
    count: usize,
}

impl Bin {
    fn merge(self, other: Self) -> Self {
        let bounds = match (self.bounds, other.bounds) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        Self {
            bounds,
            count: self.count + other.count,
        }
    }

    fn weighted_area(self) -> f32 {
        self.bounds
            .map_or(0.0, |bounds| bounds.surface_area() * self.count as f32)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Split {
    axis: usize,
    boundary: usize,
    origin: f32,
    scale: f32,
    pub(super) cost: f32,
}

impl Split {
    fn bin(self, primitive: &BuildPrimitive) -> usize {
        (((primitive.centroid.to_array()[self.axis] - self.origin) * self.scale) as usize)
            .min(BIN_COUNT - 1)
    }

    pub(super) fn partition(self, primitives: &mut [BuildPrimitive]) -> usize {
        let mut left = 0;
        for current in 0..primitives.len() {
            if self.bin(&primitives[current]) <= self.boundary {
                primitives.swap(left, current);
                left += 1;
            }
        }
        left
    }
}

pub(super) fn best_split(primitives: &[BuildPrimitive], parent: Aabb) -> Option<Split> {
    let area = parent.surface_area();
    if !area.is_finite() || area <= 0.0 {
        return None;
    }
    let centroid_bounds = centroid_bounds(primitives);
    let extent = centroid_bounds.extent().to_array();
    let min = centroid_bounds.min.to_array();
    let mut best: Option<Split> = None;
    for axis in 0..3 {
        let scale = BIN_COUNT as f32 / extent[axis];
        if !scale.is_finite() || scale <= 0.0 {
            continue;
        }
        let mut candidate = Split {
            axis,
            boundary: 0,
            origin: min[axis],
            scale,
            cost: f32::INFINITY,
        };
        let mut bins = [Bin::default(); BIN_COUNT];
        for primitive in primitives {
            let bin = &mut bins[candidate.bin(primitive)];
            bin.bounds = Some(
                bin.bounds
                    .map_or(primitive.bounds, |bounds| bounds.union(primitive.bounds)),
            );
            bin.count += 1;
        }
        let mut suffix = [Bin::default(); BIN_COUNT];
        suffix[BIN_COUNT - 1] = bins[BIN_COUNT - 1];
        for index in (0..BIN_COUNT - 1).rev() {
            suffix[index] = bins[index].merge(suffix[index + 1]);
        }
        let mut left = Bin::default();
        for index in 0..BIN_COUNT - 1 {
            left = left.merge(bins[index]);
            let right = suffix[index + 1];
            if left.count == 0 || right.count == 0 {
                continue;
            }
            // Normalize by the parent area and price a node visit as one triangle test.
            let cost = 1.0 + (left.weighted_area() + right.weighted_area()) / area;
            if cost.is_finite() && best.is_none_or(|prev| cost < prev.cost) {
                candidate.boundary = index;
                candidate.cost = cost;
                best = Some(candidate);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::{BuildMethod, Bvh, NodeKind};
    use crate::geometry::Triangle;
    use crate::math::Vec3;
    use crate::scene::{Geometry, Surface};

    fn triangle(x: f32) -> Surface {
        Surface {
            geometry: Geometry::Triangle(
                Triangle::new(
                    Vec3::new(x, 0.0, 0.0),
                    Vec3::new(x + 1.0, 0.0, 0.0),
                    Vec3::new(x, 1.0, 0.0),
                )
                .unwrap(),
            ),
            material: 0,
        }
    }

    #[test]
    fn sah_separates_clusters_and_accepts_an_overlapping_leaf() {
        let mut clusters = vec![triangle(0.0); 6];
        clusters.extend([triangle(120.0); 13]);
        let bvh = Bvh::build(&clusters, BuildMethod::Sah).unwrap();
        let NodeKind::Branch { left, right } = bvh.nodes[0].kind else {
            panic!("well-separated clusters should split");
        };
        assert!(bvh.nodes[left as usize].bounds.max.x < bvh.nodes[right as usize].bounds.min.x);
        let one_cluster = Bvh::build(&clusters[..6], BuildMethod::Sah).unwrap();
        assert_eq!(one_cluster.stats().nodes, 1);
        assert_eq!(one_cluster.stats().max_leaf_size, 6);
    }

    #[test]
    fn sah_falls_back_with_many_equal_centroids() {
        let bvh = Bvh::build(&[triangle(0.0); 100], BuildMethod::Sah).unwrap();
        assert!(bvh.stats().nodes > 1);
        assert!(bvh.stats().max_leaf_size <= MAX_SAH_LEAF_SIZE);
        bvh.flatten(1).unwrap();
    }
}
