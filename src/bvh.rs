mod packed;
mod sah;
mod traversal;

pub use packed::{FlatBvh, PackedNode, PackedTriangle};

use crate::geometry::{Aabb, Sphere, SurfaceHit, Triangle};
use crate::math::{Ray, Vec3};
use crate::scene::{Geometry, Surface};

pub const TARGET_LEAF_SIZE: usize = 4;
pub const STACK_CAPACITY: usize = 64;
const MAX_PRIMITIVES: usize = (1 << 30) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildMethod {
    Median,
    Sah,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BuildStats {
    pub nodes: usize,
    pub leaves: usize,
    pub triangles: usize,
    pub direct_spheres: usize,
    pub max_depth: usize,
    pub max_leaf_size: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrimitiveHit {
    pub id: u32,
    pub geometry: SurfaceHit,
}

#[derive(Clone, Copy, Debug)]
struct IndexedTriangle {
    id: u32,
    material: u32,
    triangle: Triangle,
}

#[derive(Clone, Copy, Debug)]
struct IndexedSphere {
    id: u32,
    material: u32,
    sphere: Sphere,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Aabb,
    kind: NodeKind,
}

#[derive(Clone, Copy, Debug)]
enum NodeKind {
    Branch { left: u32, right: u32 },
    Leaf { start: u32, count: u32 },
}

#[derive(Debug)]
pub struct Bvh {
    nodes: Vec<Node>,
    triangles: Vec<IndexedTriangle>,
    direct: Vec<IndexedSphere>,
    stats: BuildStats,
}

impl Bvh {
    pub fn build(surfaces: &[Surface], method: BuildMethod) -> Result<Self, &'static str> {
        if surfaces.len() > MAX_PRIMITIVES {
            return Err("too many primitives for 31-bit packed BVH node indices");
        }
        let mut primitives = Vec::new();
        let mut direct = Vec::new();
        for (index, surface) in surfaces.iter().enumerate() {
            let id = index as u32;
            let material =
                u32::try_from(surface.material).map_err(|_| "material ID exceeds u32")?;
            match surface.geometry {
                Geometry::Triangle(triangle) => {
                    let bounds = triangle_bounds(triangle)?;
                    primitives.push(BuildPrimitive {
                        triangle: IndexedTriangle {
                            id,
                            material,
                            triangle,
                        },
                        bounds,
                        centroid: bounds.centroid(),
                    });
                }
                Geometry::Sphere(sphere) => direct.push(IndexedSphere {
                    id,
                    material,
                    sphere,
                }),
            }
        }
        let mut builder = Builder {
            method,
            nodes: Vec::new(),
            stats: BuildStats {
                triangles: primitives.len(),
                direct_spheres: direct.len(),
                ..Default::default()
            },
        };
        if !primitives.is_empty() {
            builder.build_node(&mut primitives, 0, 1);
        }
        builder.stats.nodes = builder.nodes.len();
        Ok(Self {
            nodes: builder.nodes,
            triangles: primitives
                .into_iter()
                .map(|primitive| primitive.triangle)
                .collect(),
            direct,
            stats: builder.stats,
        })
    }

    pub fn stats(&self) -> BuildStats {
        self.stats
    }

    pub fn triangle_bounds(&self) -> Option<Aabb> {
        self.nodes.first().map(|node| node.bounds)
    }

    pub fn closest_hit(&self, ray: Ray, t_min: f32, t_max: f32) -> Option<PrimitiveHit> {
        traversal::walk::<false>(self, ray, t_min, t_max)
    }

    pub fn occluded(&self, ray: Ray, t_min: f32, t_max: f32) -> bool {
        traversal::walk::<true>(self, ray, t_min, t_max).is_some()
    }
}

impl traversal::Hierarchy for Bvh {
    fn has_root(&self) -> bool {
        !self.nodes.is_empty()
    }

    fn node(&self, id: u32) -> Node {
        self.nodes[id as usize]
    }

    fn triangle(&self, slot: u32) -> IndexedTriangle {
        self.triangles[slot as usize]
    }

    fn direct_spheres(&self) -> &[IndexedSphere] {
        &self.direct
    }
}

struct BuildPrimitive {
    triangle: IndexedTriangle,
    bounds: Aabb,
    centroid: Vec3,
}

struct Builder {
    method: BuildMethod,
    nodes: Vec<Node>,
    stats: BuildStats,
}

impl Builder {
    fn build_node(&mut self, primitives: &mut [BuildPrimitive], start: usize, depth: usize) -> u32 {
        let bounds = primitives
            .iter()
            .map(|p| p.bounds)
            .reduce(Aabb::union)
            .unwrap();
        let index = self.nodes.len() as u32;
        self.nodes.push(Node {
            bounds,
            kind: NodeKind::Leaf {
                start: start as u32,
                count: primitives.len() as u32,
            },
        });
        self.stats.max_depth = self.stats.max_depth.max(depth);
        let midpoint = if depth < STACK_CAPACITY && primitives.len() > TARGET_LEAF_SIZE {
            self.partition(primitives, bounds)
        } else {
            None
        };
        let Some(midpoint) = midpoint else {
            self.stats.leaves += 1;
            self.stats.max_leaf_size = self.stats.max_leaf_size.max(primitives.len());
            return index;
        };
        let (left, right) = primitives.split_at_mut(midpoint);
        let left = self.build_node(left, start, depth + 1);
        let right = self.build_node(right, start + midpoint, depth + 1);
        self.nodes[index as usize].kind = NodeKind::Branch { left, right };
        index
    }

    fn partition(&self, primitives: &mut [BuildPrimitive], bounds: Aabb) -> Option<usize> {
        if self.method == BuildMethod::Sah {
            let count = primitives.len();
            let split = sah::best_split(primitives, bounds);
            if count <= sah::MAX_SAH_LEAF_SIZE && split.is_none_or(|s| s.cost >= count as f32) {
                return None;
            }
            if let Some(split) = split {
                let midpoint = split.partition(primitives);
                // A median fallback keeps pathological SAH splits away from the stack cap.
                let min_side = (count / 16).max(1);
                if midpoint >= min_side && count - midpoint >= min_side {
                    return Some(midpoint);
                }
            }
        }
        Some(median_partition(primitives))
    }
}

fn median_partition(primitives: &mut [BuildPrimitive]) -> usize {
    let bounds = centroid_bounds(primitives);
    let [x, y, z] = bounds.extent().to_array();
    let axis = if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    };
    let midpoint = primitives.len() / 2;
    primitives.select_nth_unstable_by(midpoint, |a, b| {
        a.centroid.to_array()[axis]
            .total_cmp(&b.centroid.to_array()[axis])
            .then_with(|| a.triangle.id.cmp(&b.triangle.id))
    });
    midpoint
}

fn centroid_bounds(primitives: &[BuildPrimitive]) -> Aabb {
    primitives
        .iter()
        .map(|p| Aabb {
            min: p.centroid,
            max: p.centroid,
        })
        .reduce(Aabb::union)
        .unwrap()
}

fn triangle_bounds(triangle: Triangle) -> Result<Aabb, &'static str> {
    let [a, b, c] = triangle.vertices();
    if !a.is_finite() || !b.is_finite() || !c.is_finite() {
        return Err("triangle vertices overflow BVH bounds");
    }
    let bounds = Aabb { min: a, max: a }
        .union(Aabb { min: b, max: b })
        .union(Aabb { min: c, max: c });

    // Cover thin triangles and f32 intersection roundoff on shared edges.
    let min = bounds.min.to_array();
    let max = bounds.max.to_array();
    let pad =
        |axis: usize| (min[axis].abs().max(max[axis].abs()) * (8.0 * f32::EPSILON)).max(1.0e-5);
    let delta = Vec3::new(pad(0), pad(1), pad(2));
    let [lo_x, lo_y, lo_z] = (bounds.min - delta).to_array().map(|v| v.max(f32::MIN));
    let [hi_x, hi_y, hi_z] = (bounds.max + delta).to_array().map(|v| v.min(f32::MAX));
    Aabb::new(Vec3::new(lo_x, lo_y, lo_z), Vec3::new(hi_x, hi_y, hi_z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::cornell;

    #[test]
    fn empty_and_sphere_only_scenes_have_no_triangle_root() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0));
        let empty = Bvh::build(&[], BuildMethod::Median).unwrap();
        assert_eq!(empty.stats(), BuildStats::default());
        assert!(empty.closest_hit(ray, 0.0, 10.0).is_none());
        assert!(!empty.occluded(ray, 0.0, 10.0));
        let sphere = Surface {
            geometry: Geometry::Sphere(Sphere::new(Vec3::ZERO, 1.0).unwrap()),
            material: 0,
        };
        let bvh = Bvh::build(&[sphere], BuildMethod::Median).unwrap();
        assert!(bvh.triangle_bounds().is_none());
        assert_eq!(bvh.stats().direct_spheres, 1);
        assert_eq!(bvh.closest_hit(ray, 0.0, 1.0).unwrap().id, 0);
        assert!(!bvh.occluded(ray, 0.0, 0.99));
        assert!(bvh.occluded(ray, 0.0, 1.0));
    }

    #[test]
    fn median_handles_equal_centroids_and_keeps_the_lowest_id_on_exact_ties() {
        let triangle = Triangle::new(
            Vec3::new(-2.0, -2.0, 0.0),
            Vec3::new(2.0, -2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        )
        .unwrap();
        let surface = Surface {
            geometry: Geometry::Triangle(triangle),
            material: 0,
        };
        let bvh = Bvh::build(&[surface; 100], BuildMethod::Median).unwrap();
        assert_eq!(bvh.stats().triangles, 100);
        assert!(bvh.stats().max_leaf_size <= TARGET_LEAF_SIZE);
        assert!(bvh.stats().max_depth <= STACK_CAPACITY);
        let ray = Ray::new(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(bvh.closest_hit(ray, 0.0, 1.0).unwrap().id, 0);
        assert!(bvh.closest_hit(ray, 1.0, 2.0).is_none());
    }

    #[test]
    fn median_agrees_with_cornell_camera_queries_and_bounded_shadows() {
        let (scene, camera) = cornell(4.0 / 3.0).unwrap();
        let bvh = Bvh::build(scene.surfaces(), BuildMethod::Median).unwrap();
        assert!(bvh.stats().nodes > 1);
        for y in 0..32 {
            for x in 0..32 {
                let ray = camera.ray(x as f32 / 31.0, y as f32 / 31.0);
                let expected = scene.closest_hit(ray, 0.0, 100.0);
                let actual = bvh.closest_hit(ray, 0.0, 100.0);
                assert_eq!(
                    actual.map(|hit| (hit.id as usize, hit.geometry)),
                    expected.map(|hit| (hit.primitive_id, hit.geometry))
                );
                assert_eq!(bvh.occluded(ray, 0.1, 4.0), scene.occluded(ray, 0.1, 4.0));
            }
        }
    }
}
