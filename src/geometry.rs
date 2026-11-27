use crate::math::{Ray, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceHit {
    pub t: f32,
    pub geometric_normal: Vec3,
    pub barycentric: Option<Vec3>,
}

#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub(crate) origin: Vec3,
    pub(crate) edge_u: Vec3,
    pub(crate) edge_v: Vec3,
    pub(crate) area_normal: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) parallel_epsilon: f32,
}

impl Triangle {
    pub fn new(v0: Vec3, v1: Vec3, v2: Vec3) -> Result<Self, &'static str> {
        if !v0.is_finite() || !v1.is_finite() || !v2.is_finite() {
            return Err("triangle vertices must be finite");
        }
        let edge_u = v1 - v0;
        let edge_v = v2 - v0;
        let unit_u = edge_u.try_unit().ok_or("invalid triangle edge")?;
        let unit_v = edge_v.try_unit().ok_or("invalid triangle edge")?;
        if unit_u.cross(unit_v).length_squared() < 1.0e-12 {
            return Err("triangle is degenerate or nearly collinear");
        }
        let cross = edge_u.cross(edge_v);
        let length = cross.length();
        if !length.is_finite() || length <= 0.0 {
            return Err("triangle area is outside the supported range");
        }
        Ok(Self {
            origin: v0,
            edge_u,
            edge_v,
            area_normal: cross,
            normal: cross / length,
            parallel_epsilon: 8.0 * f32::EPSILON * length,
        })
    }

    pub fn vertices(self) -> [Vec3; 3] {
        [
            self.origin,
            self.origin + self.edge_u,
            self.origin + self.edge_v,
        ]
    }

    /// Two-sided Möller–Trumbore, using an exclusive lower bound and inclusive
    /// upper bound. Renderer rays are unit length.
    #[inline]
    pub fn intersect(self, ray: Ray, t_min: f32, t_max: f32) -> Option<SurfaceHit> {
        // Both det and the t numerator are scalar triple products. Reorder
        // their operands to reuse the precomputed edge cross product.
        let determinant = -ray.direction.dot(self.area_normal);
        let determinant_abs = determinant.abs();
        if determinant_abs <= self.parallel_epsilon {
            return None;
        }
        let sign = 1.0_f32.copysign(determinant);
        let s = ray.origin - self.origin;
        let t_scaled = s.dot(self.area_normal) * sign;
        let upper_scaled = t_max * determinant_abs;
        // Reject clearly out-of-range candidates before barycentric work.
        // Leave a rounding margin and check the inclusive bound after dividing.
        if (t_min == 0.0 && t_scaled <= 0.0)
            || t_scaled > upper_scaled + upper_scaled.abs() * f32::EPSILON
        {
            return None;
        }
        let p = ray.direction.cross(self.edge_v);
        let u = s.dot(p) * sign;
        if u < 0.0 || u > determinant_abs {
            return None;
        }
        let q = s.cross(self.edge_u);
        let v = ray.direction.dot(q) * sign;
        if v < 0.0 || u + v > determinant_abs {
            return None;
        }
        let t = t_scaled / determinant_abs;
        if t_min < t && t <= t_max && t.is_finite() {
            let inverse_determinant = determinant_abs.recip();
            let u = u * inverse_determinant;
            let v = v * inverse_determinant;
            Some(SurfaceHit {
                t,
                geometric_normal: self.normal,
                barycentric: Some(Vec3::new(1.0 - u - v, u, v)),
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sphere {
    pub(crate) center: Vec3,
    pub(crate) radius: f32,
    radius_squared: f32,
}

impl Sphere {
    pub fn new(center: Vec3, radius: f32) -> Result<Self, &'static str> {
        let radius_squared = radius * radius;
        if !center.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !radius_squared.is_finite()
            || radius_squared == 0.0
        {
            return Err("sphere requires a finite center and a positive, representable radius");
        }
        Ok(Self {
            center,
            radius,
            radius_squared,
        })
    }

    #[inline]
    pub fn intersect(self, ray: Ray, t_min: f32, t_max: f32) -> Option<SurfaceHit> {
        let relative = ray.origin - self.center;
        let a = ray.direction.length_squared();
        let half_b = relative.dot(ray.direction);
        let c = relative.length_squared() - self.radius_squared;
        let discriminant = half_b * half_b - a * c;
        if !discriminant.is_finite() || discriminant < 0.0 || a <= 0.0 {
            return None;
        }
        let root = discriminant.sqrt();
        // Compute one root without subtracting nearly equal values. The product
        // of the roots is c/a, which gives the other root.
        let q = -half_b - root.copysign(half_b);
        let first = q / a;
        let second = if q == 0.0 { first } else { c / q };
        let near = first.min(second);
        let far = first.max(second);
        let t = if t_min < near && near <= t_max {
            near
        } else if t_min < far && far <= t_max {
            far
        } else {
            return None;
        };
        t.is_finite().then(|| SurfaceHit {
            t,
            geometric_normal: (ray.at(t) - self.center) / self.radius,
            barycentric: None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Result<Self, &'static str> {
        if min.is_finite() && max.is_finite() && min.x <= max.x && min.y <= max.y && min.z <= max.z
        {
            Ok(Self { min, max })
        } else {
            Err("invalid axis-aligned bounds")
        }
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: Vec3::new(
                self.min.x.min(other.min.x),
                self.min.y.min(other.min.y),
                self.min.z.min(other.min.z),
            ),
            max: Vec3::new(
                self.max.x.max(other.max.x),
                self.max.y.max(other.max.y),
                self.max.z.max(other.max.z),
            ),
        }
    }

    pub fn contains(self, inner: Self) -> bool {
        self.min.x <= inner.min.x
            && self.min.y <= inner.min.y
            && self.min.z <= inner.min.z
            && self.max.x >= inner.max.x
            && self.max.y >= inner.max.y
            && self.max.z >= inner.max.z
    }

    pub fn extent(self) -> Vec3 {
        self.max - self.min
    }

    pub fn centroid(self) -> Vec3 {
        self.min * 0.5 + self.max * 0.5
    }

    pub fn surface_area(self) -> f32 {
        let Vec3 { x, y, z } = self.extent();
        2.0 * (x * y + y * z + z * x)
    }

    /// Bounds are closed so rays touching thin or degenerate boxes survive
    /// coarse culling. The primitive decides whether the hit itself is valid.
    #[inline]
    pub fn intersect(self, ray: Ray, mut enter: f32, mut exit: f32) -> Option<(f32, f32)> {
        if enter.is_nan() || exit.is_nan() || enter > exit {
            return None;
        }
        for axis in 0..3 {
            let origin = ray.origin.to_array()[axis];
            let direction = ray.direction.to_array()[axis];
            let lo = self.min.to_array()[axis];
            let hi = self.max.to_array()[axis];
            if !origin.is_finite() || !direction.is_finite() {
                return None;
            }
            if direction == 0.0 {
                if origin < lo || origin > hi {
                    return None;
                }
                continue;
            }
            let first = (lo - origin) / direction;
            let second = (hi - origin) / direction;
            enter = enter.max(first.min(second));
            exit = exit.min(first.max(second));
            if enter > exit {
                return None;
            }
        }
        Some((enter, exit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_hits_both_sides_with_expected_barycentrics() {
        let tri = Triangle::new(
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        )
        .unwrap();
        for z in [-1.0_f32, 1.0] {
            let ray = Ray::new(Vec3::new(0.5, 1.0, z), Vec3::new(0.0, 0.0, -z));
            let hit = tri.intersect(ray, 0.0, 1.0).unwrap();
            assert_eq!(hit.t, 1.0);
            assert_eq!(hit.barycentric, Some(Vec3::new(0.25, 0.25, 0.5)));
            assert_eq!(hit.geometric_normal, Vec3::new(0.0, 0.0, 1.0));
            assert!(tri.intersect(ray, 1.0, 2.0).is_none());
            assert!(
                tri.intersect(Ray::new(ray.origin, -ray.direction), 0.0, 2.0)
                    .is_none()
            );
        }
        let down = Vec3::new(0.0, 0.0, -1.0);
        assert!(
            tri.intersect(Ray::new(Vec3::new(1.0, 1.0, 1.0), down), 0.0, 2.0)
                .is_some()
        );
        assert!(
            tri.intersect(Ray::new(Vec3::new(1.1, 1.0, 1.0), down), 0.0, 2.0)
                .is_none()
        );
        assert!(
            tri.intersect(Ray::new(Vec3::ONE, Vec3::new(1.0, 0.0, 0.0)), 0.0, 2.0)
                .is_none()
        );
    }

    #[test]
    fn shallow_incidence_respects_the_ray_interval() {
        let triangle = Triangle::new(
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        )
        .unwrap();
        let direction = Vec3::new(1.0, 0.0, -0.001).try_unit().unwrap();
        let ray = Ray::new(Vec3::new(0.25, 0.25, 0.0002), direction);
        let expected_t = ray.origin.z / -direction.z;
        assert_eq!(
            triangle.intersect(ray, 0.0, expected_t).unwrap().t,
            expected_t
        );
        assert!(triangle.intersect(ray, 0.0, expected_t - 0.001).is_none());
    }

    #[test]
    fn precomputed_triangle_terms_preserve_hits_and_closest_bounds() {
        use crate::sampling::SampleRng;

        let mut rng = SampleRng::new(502, 71, 0);
        for index in 0..512 {
            let mut vector = || Vec3::new(rng.uniform(), rng.uniform(), rng.uniform());
            let v0 = (vector() - Vec3::splat(0.5)) * 10.0;
            let e1 = Vec3::new(1.0, 0.0, 0.0) + vector() * 0.25;
            let e2 = Vec3::new(0.0, 1.0, 0.0) + vector() * 0.25;
            let triangle = Triangle::new(v0, v0 + e1, v0 + e2).unwrap();
            let (u, v) = match index % 3 {
                0 => (0.2, 0.3),
                1 => (-0.2, 0.3),
                _ => (0.7, 0.7),
            };
            let point = v0 + e1 * u + e2 * v;
            let normal = e1.cross(e2).try_unit().unwrap();
            // Keep generated rays away from grazing incidence so rounding
            // the constructed origin does not magnify the distance error.
            let side = if index % 2 == 0 { 1.0 } else { -1.0 };
            let direction = (normal * side + vector() * 0.25).try_unit().unwrap();
            let ray = Ray::new(point - direction * 2.5, direction);
            let hit = triangle.intersect(ray, 0.0, 3.0);
            if index % 3 == 0 {
                let hit = hit.unwrap();
                assert!(
                    (hit.t - 2.5).abs() < 1.0e-4,
                    "case {index}: t={:.8}, incidence={:.8}",
                    hit.t,
                    direction.dot(hit.geometric_normal)
                );
                assert!((hit.barycentric.unwrap() - Vec3::new(0.5, u, v)).length() < 1.0e-4);
                assert!(triangle.intersect(ray, 0.0, hit.t).is_some());
                assert!(triangle.intersect(ray, hit.t, 3.0).is_none());
            } else {
                assert!(hit.is_none());
            }
        }
    }

    #[test]
    fn rejects_degenerate_and_nonfinite_geometry() {
        let right = Vec3::new(2.0, 0.0, 0.0);
        assert!(Triangle::new(Vec3::ZERO, right, Vec3::new(1.0, 1.0e-8, 0.0)).is_err());
        assert!(Triangle::new(Vec3::ZERO, right, Vec3::splat(f32::INFINITY)).is_err());
        assert!(Sphere::new(Vec3::ZERO, -1.0).is_err());
        assert!(Sphere::new(Vec3::splat(f32::NAN), 1.0).is_err());
    }

    #[test]
    fn sphere_hits_from_outside_inside_and_on_tangent() {
        let sphere = Sphere::new(Vec3::ZERO, 1.0).unwrap();
        let down = Vec3::new(0.0, 0.0, -1.0);
        let forward = Ray::new(Vec3::new(0.0, 0.0, 3.0), down);
        assert_eq!(sphere.intersect(forward, 0.0, 100.0).unwrap().t, 2.0);
        assert_eq!(sphere.intersect(forward, 2.0, 100.0).unwrap().t, 4.0);
        assert_eq!(
            sphere
                .intersect(Ray::new(Vec3::ZERO, down), 0.0, 100.0)
                .unwrap()
                .t,
            1.0
        );
        let tangent = Ray::new(Vec3::new(1.0, 0.0, 3.0), down);
        assert_eq!(sphere.intersect(tangent, 0.0, 100.0).unwrap().t, 3.0);
        assert!(
            sphere
                .intersect(Ray::new(tangent.origin + Vec3::ONE, down), 0.0, 100.0)
                .is_none()
        );
    }

    #[test]
    fn slabs_accept_parallel_boundary_inside_and_grazing_rays() {
        let bounds = Aabb::new(Vec3::ZERO, Vec3::ONE).unwrap();
        let dx = Vec3::new(1.0, -0.0, 0.0);
        assert_eq!(
            bounds.intersect(Ray::new(Vec3::new(-1.0, 0.0, 0.5), dx), 0.0, 4.0),
            Some((1.0, 2.0))
        );
        assert_eq!(
            bounds.intersect(Ray::new(Vec3::new(0.5, 0.5, 0.5), dx), 0.0, 4.0),
            Some((0.0, 0.5))
        );
        assert_eq!(
            bounds.intersect(Ray::new(Vec3::new(-1.0, 1.001, 0.5), dx), 0.0, 4.0),
            None
        );
        assert_eq!(
            bounds.intersect(Ray::new(Vec3::new(2.0, 1.0, 0.5), dx), 0.0, 4.0),
            None
        );
        let thin = Aabb::new(Vec3::ZERO, Vec3::new(0.0, 1.0, 1.0)).unwrap();
        assert_eq!(
            thin.intersect(Ray::new(Vec3::new(-1.0, 0.5, 0.5), dx), 0.0, 4.0),
            Some((1.0, 1.0))
        );
    }
}
