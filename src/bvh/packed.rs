use bytemuck::{Pod, Zeroable};

use crate::geometry::{Aabb, Triangle};
use crate::math::{Ray, Vec3};

use super::{
    BuildStats, Bvh, IndexedSphere, IndexedTriangle, Node, NodeKind, PrimitiveHit, STACK_CAPACITY,
    traversal, triangle_bounds,
};

const LEAF_BIT: u32 = 1 << 31;

/// WGSL storage record with vec3/u32 pairs at offsets 0/12 and 16/28.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct PackedNode {
    pub min: [f32; 3],
    pub first: u32,
    pub max: [f32; 3],
    pub second_or_leaf: u32,
}

impl PackedNode {
    fn encode(node: Node) -> Self {
        let (first, second_or_leaf) = match node.kind {
            NodeKind::Branch { left, right } => (left, right),
            NodeKind::Leaf { start, count } => (start, LEAF_BIT | count),
        };
        Self {
            min: node.bounds.min.to_array(),
            first,
            max: node.bounds.max.to_array(),
            second_or_leaf,
        }
    }

    #[inline]
    fn decode(self) -> Node {
        let kind = if self.second_or_leaf & LEAF_BIT != 0 {
            NodeKind::Leaf {
                start: self.first,
                count: self.second_or_leaf & !LEAF_BIT,
            }
        } else {
            NodeKind::Branch {
                left: self.first,
                right: self.second_or_leaf,
            }
        };
        let [x0, y0, z0] = self.min;
        let [x1, y1, z1] = self.max;
        Node {
            bounds: Aabb {
                min: Vec3::new(x0, y0, z0),
                max: Vec3::new(x1, y1, z1),
            },
            kind,
        }
    }
}

/// WGSL storage record. Stores the intersection coefficients to preserve CPU
/// parity even where reconstructing a rounded vertex would change an edge.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct PackedTriangle {
    pub origin: [f32; 3],
    pub primitive_id: u32,
    pub edge_u: [f32; 3],
    pub material_id: u32,
    pub edge_v: [f32; 3],
    pub parallel_epsilon: f32,
    pub area_normal: [f32; 3],
    pub reserved0: u32,
    pub normal: [f32; 3],
    pub reserved1: u32,
}

impl PackedTriangle {
    fn encode(indexed: IndexedTriangle) -> Self {
        let t = indexed.triangle;
        Self {
            origin: t.origin.to_array(),
            primitive_id: indexed.id,
            edge_u: t.edge_u.to_array(),
            material_id: indexed.material,
            edge_v: t.edge_v.to_array(),
            parallel_epsilon: t.parallel_epsilon,
            area_normal: t.area_normal.to_array(),
            reserved0: 0,
            normal: t.normal.to_array(),
            reserved1: 0,
        }
    }

    #[inline]
    fn decode(self) -> IndexedTriangle {
        let v = |[x, y, z]: [f32; 3]| Vec3::new(x, y, z);
        IndexedTriangle {
            id: self.primitive_id,
            material: self.material_id,
            triangle: Triangle {
                origin: v(self.origin),
                edge_u: v(self.edge_u),
                edge_v: v(self.edge_v),
                area_normal: v(self.area_normal),
                normal: v(self.normal),
                parallel_epsilon: self.parallel_epsilon,
            },
        }
    }
}

#[derive(Debug)]
pub struct FlatBvh {
    nodes: Vec<PackedNode>,
    triangles: Vec<PackedTriangle>,
    direct: Vec<IndexedSphere>,
    stats: BuildStats,
}

impl Bvh {
    pub fn flatten(&self, material_count: usize) -> Result<FlatBvh, &'static str> {
        let flat = FlatBvh {
            nodes: self.nodes.iter().copied().map(PackedNode::encode).collect(),
            triangles: self
                .triangles
                .iter()
                .copied()
                .map(PackedTriangle::encode)
                .collect(),
            direct: self.direct.clone(),
            stats: self.stats,
        };
        flat.validate(material_count)?;
        Ok(flat)
    }
}

impl FlatBvh {
    pub fn nodes(&self) -> &[PackedNode] {
        &self.nodes
    }

    pub fn triangles(&self) -> &[PackedTriangle] {
        &self.triangles
    }

    pub fn stats(&self) -> BuildStats {
        self.stats
    }

    /// Worst-case pending nodes for binary depth-first traversal, including root.
    pub fn stack_bound(&self) -> usize {
        self.stats.max_depth
    }

    pub fn validate_buffer_limits(
        &self,
        max_storage_binding_bytes: u64,
        max_buffer_bytes: u64,
    ) -> Result<(), &'static str> {
        let limit = max_storage_binding_bytes.min(max_buffer_bytes);
        if [size_of_val(self.nodes()), size_of_val(self.triangles())]
            .into_iter()
            .any(|bytes| bytes as u64 > limit)
        {
            return Err("packed BVH buffer exceeds the supplied device limits");
        }
        Ok(())
    }

    pub fn closest_hit(&self, ray: Ray, t_min: f32, t_max: f32) -> Option<PrimitiveHit> {
        traversal::walk::<false>(self, ray, t_min, t_max)
    }

    pub fn occluded(&self, ray: Ray, t_min: f32, t_max: f32) -> bool {
        traversal::walk::<true>(self, ray, t_min, t_max).is_some()
    }

    /// Verify bounds, topology, coverage, primitive/material IDs and stack bound.
    pub fn validate(&self, material_count: usize) -> Result<(), &'static str> {
        if self.nodes.is_empty() != self.triangles.is_empty() {
            return Err("packed root and triangle buffer disagree");
        }
        let mut seen_ids = vec![false; self.triangles.len() + self.direct.len()];
        for &IndexedSphere { id, material, .. } in &self.direct {
            check_id(&mut seen_ids, id, material, material_count)?;
        }
        let mut seen_nodes = vec![false; self.nodes.len()];
        let mut seen_slots = vec![false; self.triangles.len()];
        let mut pending = Vec::new();
        if !self.nodes.is_empty() {
            pending.push((0, 1));
        }
        let mut depth_bound = 0;
        let mut leaves = 0;
        let mut max_leaf = 0;
        while let Some((id, depth)) = pending.pop() {
            if depth > STACK_CAPACITY {
                return Err("packed hierarchy exceeds the traversal stack capacity");
            }
            depth_bound = depth_bound.max(depth);
            let seen = seen_nodes
                .get_mut(id as usize)
                .ok_or("invalid child node index")?;
            if std::mem::replace(seen, true) {
                return Err("packed node is shared or cyclic");
            }
            let node = self.nodes[id as usize].decode();
            Aabb::new(node.bounds.min, node.bounds.max)?;
            match node.kind {
                NodeKind::Branch { left, right } => {
                    for child in [left, right] {
                        let bounds = self
                            .nodes
                            .get(child as usize)
                            .ok_or("invalid child node index")?
                            .decode()
                            .bounds;
                        if !node.bounds.contains(bounds) {
                            return Err("packed parent does not contain its child");
                        }
                        pending.push((child, depth + 1));
                    }
                }
                NodeKind::Leaf { start, count } => {
                    let len = count as usize;
                    leaves += 1;
                    max_leaf = max_leaf.max(len);
                    let range = start as usize..start as usize + len;
                    let slots = seen_slots
                        .get_mut(range.clone())
                        .filter(|s| !s.is_empty())
                        .ok_or("invalid packed leaf triangle range")?;
                    for (seen, record) in slots.iter_mut().zip(&self.triangles[range]) {
                        if std::mem::replace(seen, true) {
                            return Err("packed leaf ranges overlap");
                        }
                        let IndexedTriangle {
                            id,
                            material,
                            triangle,
                        } = record.decode();
                        check_id(&mut seen_ids, id, material, material_count)?;
                        if !node.bounds.contains(triangle_bounds(triangle)?) {
                            return Err("packed leaf does not contain its triangle");
                        }
                    }
                }
            }
        }
        if seen_nodes
            .into_iter()
            .chain(seen_slots)
            .chain(seen_ids)
            .any(|visited| !visited)
        {
            return Err("packed hierarchy has unreachable nodes or primitives");
        }
        if self.stats
            != (BuildStats {
                nodes: self.nodes.len(),
                leaves,
                triangles: self.triangles.len(),
                direct_spheres: self.direct.len(),
                max_depth: depth_bound,
                max_leaf_size: max_leaf,
            })
        {
            return Err("packed hierarchy stats do not match its contents");
        }
        Ok(())
    }
}

fn check_id(
    seen_ids: &mut [bool],
    id: u32,
    material: u32,
    material_count: usize,
) -> Result<(), &'static str> {
    let seen = seen_ids
        .get_mut(id as usize)
        .ok_or("invalid packed primitive ID")?;
    if std::mem::replace(seen, true) || material as usize >= material_count {
        return Err("duplicate primitive ID or invalid material ID");
    }
    Ok(())
}

impl traversal::Hierarchy for FlatBvh {
    fn has_root(&self) -> bool {
        !self.nodes.is_empty()
    }

    #[inline]
    fn node(&self, id: u32) -> Node {
        self.nodes[id as usize].decode()
    }

    #[inline]
    fn triangle(&self, slot: u32) -> IndexedTriangle {
        self.triangles[slot as usize].decode()
    }

    fn direct_spheres(&self) -> &[IndexedSphere] {
        &self.direct
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::BuildMethod;
    use crate::scene::cornell;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn packed_storage_offsets_match_wgsl() {
        assert_eq!(
            (size_of::<PackedNode>(), align_of::<PackedNode>()),
            (32, 16)
        );
        assert_eq!(
            [
                offset_of!(PackedNode, min),
                offset_of!(PackedNode, first),
                offset_of!(PackedNode, max),
                offset_of!(PackedNode, second_or_leaf)
            ],
            [0, 12, 16, 28]
        );
        assert_eq!(
            (size_of::<PackedTriangle>(), align_of::<PackedTriangle>()),
            (80, 16)
        );
        assert_eq!(
            [
                offset_of!(PackedTriangle, origin),
                offset_of!(PackedTriangle, primitive_id),
                offset_of!(PackedTriangle, edge_u),
                offset_of!(PackedTriangle, material_id),
                offset_of!(PackedTriangle, edge_v),
                offset_of!(PackedTriangle, parallel_epsilon),
                offset_of!(PackedTriangle, area_normal),
                offset_of!(PackedTriangle, reserved0),
                offset_of!(PackedTriangle, normal),
                offset_of!(PackedTriangle, reserved1),
            ],
            [0, 12, 16, 28, 32, 44, 48, 60, 64, 76]
        );
    }

    #[test]
    fn flattened_walk_preserves_hits_and_validates_buffer_limits() {
        let (scene, camera) = cornell(4.0 / 3.0).unwrap();
        let tree = Bvh::build(scene.surfaces(), BuildMethod::Median).unwrap();
        let flat = tree.flatten(scene.materials().len()).unwrap();
        let bytes = size_of_val(flat.triangles()) as u64;
        assert!(flat.validate_buffer_limits(bytes, bytes).is_ok());
        assert!(flat.validate_buffer_limits(bytes - 1, bytes).is_err());
        assert!(flat.validate_buffer_limits(bytes, bytes - 1).is_err());
        for y in 0..16 {
            for x in 0..16 {
                let ray = camera.ray(x as f32 / 15.0, y as f32 / 15.0);
                assert_eq!(
                    flat.closest_hit(ray, 0.0, 12.0),
                    tree.closest_hit(ray, 0.0, 12.0)
                );
                assert_eq!(flat.occluded(ray, 1.0, 4.0), tree.occluded(ray, 1.0, 4.0));
            }
        }
    }

    #[test]
    fn rejects_corrupt_indices_and_ranges() {
        let (scene, _) = cornell(4.0 / 3.0).unwrap();
        let tree = Bvh::build(scene.surfaces(), BuildMethod::Median).unwrap();
        let mut flat = tree.flatten(scene.materials().len()).unwrap();
        flat.nodes[0].first = flat.nodes.len() as u32;
        assert_eq!(
            flat.validate(scene.materials().len()),
            Err("invalid child node index")
        );
        let mut flat = tree.flatten(scene.materials().len()).unwrap();
        flat.triangles[0].material_id = u32::MAX;
        assert!(flat.validate(scene.materials().len()).is_err());
        let mut flat = tree.flatten(scene.materials().len()).unwrap();
        flat.nodes
            .iter_mut()
            .find(|n| n.second_or_leaf & LEAF_BIT != 0)
            .unwrap()
            .second_or_leaf = LEAF_BIT;
        assert_eq!(
            flat.validate(scene.materials().len()),
            Err("invalid packed leaf triangle range")
        );
    }
}
