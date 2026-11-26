use std::f32::consts::PI;

use crate::math::{Ray, Vec3};
use crate::sampling::{SampleRng, cosine_hemisphere};
use crate::scene::{Hit, Material, QuadLight, Scene};

/// Secondary-ray offset in the metre-scale CPU reference fixtures.
pub const RAY_OFFSET: f32 = 1.0e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Technique {
    NextEvent,
    BsdfOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RayKind {
    Primary,
    Continuation,
    Visibility,
}

#[derive(Clone, Copy, Debug)]
pub enum PathEvent {
    Ray {
        bounce: u32,
        kind: RayKind,
        ray: Ray,
        t_max: f32,
    },
    Hit {
        bounce: u32,
        hit: Hit,
        throughput: Vec3,
    },
    Miss {
        bounce: u32,
        contribution: Vec3,
    },
    Emitter {
        bounce: u32,
        counted: bool,
        contribution: Vec3,
    },
    LightSample {
        bounce: u32,
        point: Vec3,
        pdf_solid_angle: f32,
        visible: bool,
        contribution: Vec3,
    },
    Scatter {
        bounce: u32,
        direction: Vec3,
        pdf_solid_angle: Option<f32>,
        throughput: Vec3,
    },
}

pub fn trace(
    scene: &Scene,
    mut ray: Ray,
    rng: &mut SampleRng,
    bounce_cap: u32,
    technique: Technique,
    mut observe: impl FnMut(PathEvent),
) -> Vec3 {
    let mut radiance = Vec3::ZERO;
    let mut throughput = Vec3::ONE;
    let mut previous_diffuse = false;
    for bounce in 0..=bounce_cap {
        observe(PathEvent::Ray {
            bounce,
            kind: if bounce == 0 {
                RayKind::Primary
            } else {
                RayKind::Continuation
            },
            ray,
            t_max: f32::INFINITY,
        });
        let Some(hit) = scene.closest_hit(ray, 0.0, f32::INFINITY) else {
            let contribution = throughput * scene.background(ray.direction);
            radiance += contribution;
            observe(PathEvent::Miss {
                bounce,
                contribution,
            });
            break;
        };
        observe(PathEvent::Hit {
            bounce,
            hit,
            throughput,
        });

        if let Material::Emissive { radiance: emitted } = hit.material {
            // NEE covers the diffuse connection to the registered quad. Camera,
            // mirror and unregistered-emitter connections still arrive by ray.
            let already_sampled =
                technique == Technique::NextEvent && previous_diffuse && hit.registered_light;
            let counted = hit.front_face && !already_sampled;
            let contribution = if counted {
                throughput * emitted
            } else {
                Vec3::ZERO
            };
            radiance += contribution;
            observe(PathEvent::Emitter {
                bounce,
                counted,
                contribution,
            });
            break;
        }
        if bounce == bounce_cap {
            break;
        }

        let point = ray.at(hit.geometry.t);
        let normal = hit.facing_normal();
        let (direction, pdf_solid_angle) = match hit.material {
            Material::Diffuse { albedo } => {
                if technique == Technique::NextEvent
                    && let Some(quad) = scene.light()
                {
                    radiance += estimate_direct(
                        scene,
                        quad,
                        DiffuseReceiver {
                            point,
                            normal,
                            weighted_albedo: throughput * albedo,
                        },
                        (rng.uniform(), rng.uniform()),
                        bounce,
                        &mut observe,
                    );
                }
                // The last BSDF segment can only add endpoint radiance.
                // When NEE already covers the only emitter and the background
                // is dark, that segment cannot affect the estimate.
                if technique == Technique::NextEvent
                    && bounce + 1 == bounce_cap
                    && !scene.has_unsampled_radiance()
                {
                    break;
                }
                let (direction, pdf) = cosine_hemisphere(normal, rng.uniform(), rng.uniform());
                // Lambertian f = albedo/pi and pdf = cos(theta)/pi.
                throughput = throughput * albedo;
                previous_diffuse = true;
                (direction, Some(pdf))
            }
            Material::Mirror { reflectance } => {
                throughput = throughput * reflectance;
                previous_diffuse = false;
                (ray.direction.reflect(normal), None)
            }
            Material::Emissive { .. } => unreachable!("emitter handled before scattering"),
        };
        observe(PathEvent::Scatter {
            bounce,
            direction,
            pdf_solid_angle,
            throughput,
        });
        ray = spawn_ray(point, normal, direction);
    }
    radiance
}

fn spawn_ray(point: Vec3, normal: Vec3, direction: Vec3) -> Ray {
    let side = 1.0_f32.copysign(normal.dot(direction));
    Ray::new(point + normal * (side * RAY_OFFSET), direction)
}

struct DiffuseReceiver {
    point: Vec3,
    normal: Vec3,
    weighted_albedo: Vec3,
}

fn estimate_direct(
    scene: &Scene,
    quad: QuadLight,
    receiver: DiffuseReceiver,
    sample: (f32, f32),
    bounce: u32,
    observe: &mut impl FnMut(PathEvent),
) -> Vec3 {
    let DiffuseReceiver {
        point,
        normal,
        weighted_albedo,
    } = receiver;
    let source_point = quad.sample(sample.0, sample.1);
    let delta = source_point - point;
    let distance_squared = delta.length_squared();
    let direction = delta * distance_squared.sqrt().recip();
    let receiver_cosine = normal.dot(direction);
    let emitter_cosine = quad.normal().dot(-direction);
    if !(receiver_cosine > 0.0 && emitter_cosine > 0.0) {
        observe(PathEvent::LightSample {
            bounce,
            point: source_point,
            pdf_solid_angle: 0.0,
            visible: false,
            contribution: Vec3::ZERO,
        });
        return Vec3::ZERO;
    }
    let pdf_solid_angle = distance_squared / (quad.area() * emitter_cosine);

    // Evaluate the transport geometry at the actual hit. The visibility ray
    // starts at the offset point and aims at the same, excluded light endpoint.
    let shadow_origin = spawn_ray(point, normal, direction).origin;
    let shadow_delta = source_point - shadow_origin;
    let shadow_distance = shadow_delta.length();
    let visible = if shadow_distance > RAY_OFFSET {
        let shadow = Ray::new(shadow_origin, shadow_delta * shadow_distance.recip());
        let t_max = shadow_distance - RAY_OFFSET;
        observe(PathEvent::Ray {
            bounce,
            kind: RayKind::Visibility,
            ray: shadow,
            t_max,
        });
        !scene.occluded(shadow, 0.0, t_max)
    } else {
        false
    };

    let contribution = if visible {
        weighted_albedo * quad.radiance() * (receiver_cosine / (PI * pdf_solid_angle))
    } else {
        Vec3::ZERO
    };
    observe(PathEvent::LightSample {
        bounce,
        point: source_point,
        pdf_solid_angle,
        visible,
        contribution,
    });
    contribution
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Sphere, Triangle};
    use crate::scene::{Geometry, Surface};

    fn up_quad(y: f32, material: usize) -> Surface {
        Surface {
            geometry: Geometry::Triangle(
                Triangle::new(
                    Vec3::new(-10.0, y, -10.0),
                    Vec3::new(-10.0, y, 20.0),
                    Vec3::new(20.0, y, -10.0),
                )
                .unwrap(),
            ),
            material,
        }
    }

    fn test_emitter(emitted: f32) -> QuadLight {
        QuadLight::new(
            Vec3::new(-0.5, 1.0, -0.5),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::splat(emitted),
        )
        .unwrap()
    }

    #[test]
    fn light_visibility_and_pdf_match_analytic_center_connection() {
        let light = test_emitter(2.0);
        let receiver = Vec3::ZERO;
        let normal = Vec3::new(0.0, 1.0, 0.0);
        let blocker = Surface {
            geometry: Geometry::Sphere(Sphere::new(Vec3::new(0.0, 0.5, 0.0), 0.2).unwrap()),
            material: 0,
        };
        for (surfaces, expected) in [(vec![], 2.0 / PI), (vec![blocker], 0.0)] {
            let scene = Scene::new(
                vec![Material::Diffuse { albedo: Vec3::ONE }],
                surfaces,
                Some(light),
                Vec3::ZERO,
            )
            .unwrap();
            let mut samples = Vec::new();
            let value = estimate_direct(
                &scene,
                light,
                DiffuseReceiver {
                    point: receiver,
                    normal,
                    weighted_albedo: Vec3::ONE,
                },
                (0.5, 0.5),
                0,
                &mut |event| samples.push(event),
            );
            assert!((value.x - expected).abs() < 1.0e-6);
            assert!(matches!(
                samples.last().unwrap(),
                PathEvent::LightSample { pdf_solid_angle, visible, .. }
                    if *pdf_solid_angle == 1.0 && *visible == (expected > 0.0)
            ));
        }
    }

    #[test]
    fn light_off_with_black_background_and_zero_bounce_has_no_indirect() {
        let ray = Ray::new(Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, -1.0, 0.0));
        for (emission, cap, should_be_lit) in [(0.0, 3, false), (2.0, 0, false), (2.0, 1, true)] {
            let scene = Scene::new(
                vec![Material::Diffuse { albedo: Vec3::ONE }],
                vec![up_quad(0.0, 0)],
                Some(test_emitter(emission)),
                Vec3::ZERO,
            )
            .unwrap();
            let result = trace(
                &scene,
                ray,
                &mut SampleRng::new(11, 0, 0),
                cap,
                Technique::NextEvent,
                |_| {},
            );
            assert_eq!(result.x > 0.0, should_be_lit);
        }
    }

    #[test]
    fn primary_and_mirror_emission_and_back_face_are_handled() {
        let scene = Scene::new(
            vec![Material::Mirror {
                reflectance: Vec3::splat(0.75),
            }],
            vec![up_quad(0.0, 0)],
            Some(test_emitter(2.0)),
            Vec3::ZERO,
        )
        .unwrap();
        for technique in [Technique::NextEvent, Technique::BsdfOnly] {
            for (origin_y, direction_y, cap, value) in [
                (0.4, -1.0, 1, 1.5),
                (0.4, -1.0, 0, 0.0),
                (0.4, 1.0, 0, 2.0),
                (1.4, -1.0, 3, 0.0),
            ] {
                let ray = Ray::new(
                    Vec3::new(0.1, origin_y, 0.2),
                    Vec3::new(0.0, direction_y, 0.0),
                );
                assert_eq!(
                    trace(
                        &scene,
                        ray,
                        &mut SampleRng::new(11, 0, 0),
                        cap,
                        technique,
                        |_| {}
                    ),
                    Vec3::splat(value)
                );
            }
        }
    }

    #[test]
    fn background_and_unregistered_emission_remain_visible_after_scatter() {
        let ray = Ray::new(Vec3::new(0.1, 0.4, 0.2), Vec3::new(0.0, -1.0, 0.0));
        let blocked = Scene::new(
            vec![
                Material::Diffuse { albedo: Vec3::ONE },
                Material::Emissive {
                    radiance: Vec3::splat(3.0),
                },
            ],
            vec![
                up_quad(0.0, 0),
                Surface {
                    geometry: Geometry::Triangle(
                        Triangle::new(
                            Vec3::new(-10.0, 1.0, -10.0),
                            Vec3::new(20.0, 1.0, -10.0),
                            Vec3::new(-10.0, 1.0, 20.0),
                        )
                        .unwrap(),
                    ),
                    material: 1,
                },
            ],
            None,
            Vec3::splat(0.2),
        )
        .unwrap();
        let clear = Scene::new(
            vec![Material::Diffuse { albedo: Vec3::ONE }],
            vec![up_quad(0.0, 0)],
            None,
            Vec3::splat(0.2),
        )
        .unwrap();
        for technique in [Technique::NextEvent, Technique::BsdfOnly] {
            assert_eq!(
                trace(
                    &clear,
                    ray,
                    &mut SampleRng::new(11, 0, 0),
                    1,
                    technique,
                    |_| {}
                ),
                Vec3::splat(0.2)
            );
            assert_eq!(
                trace(
                    &blocked,
                    ray,
                    &mut SampleRng::new(11, 0, 0),
                    1,
                    technique,
                    |_| {}
                ),
                Vec3::splat(3.0)
            );
        }
    }

    #[test]
    fn independent_bsdf_and_nee_estimates_agree_within_measured_uncertainty() {
        let scene = Scene::new(
            vec![Material::Diffuse {
                albedo: Vec3::splat(0.8),
            }],
            vec![up_quad(0.0, 0)],
            Some(test_emitter(2.0)),
            Vec3::ZERO,
        )
        .unwrap();
        let ray = Ray::new(Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, -1.0, 0.0));
        let estimate = |technique, initial_seed: u32| {
            let batches: Vec<f64> = (0..12)
                .map(|batch| {
                    (0..8192)
                        .map(|sample| {
                            trace(
                                &scene,
                                ray,
                                &mut SampleRng::new(initial_seed + batch, 0, sample),
                                1,
                                technique,
                                |_| {},
                            )
                            .x as f64
                        })
                        .sum::<f64>()
                        / 8192.0
                })
                .collect();
            let n = batches.len() as f64;
            let mean = batches.iter().sum::<f64>() / n;
            let standard_error =
                (batches.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n * (n - 1.0))).sqrt();
            (mean, standard_error)
        };
        let (bsdf, bsdf_error) = estimate(Technique::BsdfOnly, 12_001);
        let (nee, nee_error) = estimate(Technique::NextEvent, 24_001);
        let four_sigma = 4.0 * bsdf_error.hypot(nee_error);
        println!(
            "BSDF {bsdf:.6} ± {bsdf_error:.6} SE; NEE {nee:.6} ± {nee_error:.6} SE; four SE {four_sigma:.6}"
        );
        assert!((0.2..0.6).contains(&nee));
        assert!((bsdf - nee).abs() <= four_sigma);
    }
}
