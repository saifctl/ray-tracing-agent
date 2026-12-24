//! A CPU path tracer: spheres and boxes, lit by a sky, an optional sun and light materials.

use std::f64::consts::TAU;
use std::sync::Mutex;

use glam::DVec3;

use crate::scene::{Material, Object, Scene, Shape};

const MAX_BOUNCES: usize = 12;
/// Keeps a bounced ray from hitting the surface it starts on.
const EPSILON: f64 = 1e-4;

/// Renders to 8-bit sRGB, using every core. The scene must have passed `validate`.
pub fn render(scene: &Scene, width: usize, height: usize, samples: usize) -> Vec<u8> {
    let position = DVec3::from(scene.camera.position);
    let forward = (DVec3::from(scene.camera.look_at) - position).normalize();
    let right = match forward.cross(DVec3::Y).try_normalize() {
        Some(right) => right,
        None => DVec3::X, // looking straight up or down
    };
    let up = right.cross(forward);
    let half = (scene.camera.fov.to_radians() / 2.0).tan();

    let mut pixels = vec![0; width * height * 3];
    let rows = Mutex::new(pixels.chunks_mut(width * 3).enumerate());
    let work = || {
        loop {
            let Some((y, row)) = rows.lock().unwrap().next() else { break };
            let mut rng = Rng::new(y as u64);
            for (x, pixel) in row.chunks_mut(3).enumerate() {
                let mut sum = DVec3::ZERO;
                for _ in 0..samples {
                    let u = (2.0 * (x as f64 + rng.next()) - width as f64) / height as f64;
                    let v = 1.0 - 2.0 * (y as f64 + rng.next()) / height as f64;
                    let direction = (forward + half * (u * right + v * up)).normalize();
                    sum += trace(scene, position, direction, &mut rng);
                }
                let color = (sum / samples as f64).clamp(DVec3::ZERO, DVec3::ONE);
                for (byte, channel) in pixel.iter_mut().zip(color.to_array()) {
                    *byte = (channel.powf(1.0 / 2.2) * 255.0).round() as u8;
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            scope.spawn(&work);
        }
    });
    pixels
}

/// The light arriving along one ray.
fn trace(scene: &Scene, mut origin: DVec3, mut direction: DVec3, rng: &mut Rng) -> DVec3 {
    let mut light = DVec3::ZERO;
    let mut throughput = DVec3::ONE;
    for _ in 0..MAX_BOUNCES {
        let Some((distance, object)) = nearest(scene, origin, direction) else {
            let t = direction.y.max(0.0).sqrt();
            let sky = DVec3::from(scene.sky.horizon).lerp(scene.sky.zenith.into(), t);
            return light + throughput * sky;
        };
        origin += distance * direction;
        let outward = normal(&object.shape, origin);
        let entering = direction.dot(outward) < 0.0;
        let normal = if entering { outward } else { -outward };

        match &object.material {
            Material::Light { color } => return light + throughput * DVec3::from(*color),
            Material::Diffuse { color } => {
                throughput *= DVec3::from(*color);
                if let Some(sun) = &scene.sun {
                    let to_sun = DVec3::from(sun.direction).normalize();
                    let cosine = normal.dot(to_sun);
                    // shortcut: glass casts a solid shadow, add caustics if glass scenes look too dark.
                    if cosine > 0.0 && nearest(scene, origin, to_sun).is_none() {
                        light += throughput * DVec3::from(sun.color) * cosine;
                    }
                }
                direction = (normal + rng.on_sphere()).try_normalize().unwrap_or(normal);
            }
            Material::Metal { color, roughness } => {
                throughput *= DVec3::from(*color);
                let mirrored = direction.reflect(normal) + *roughness * rng.on_sphere();
                direction = mirrored.try_normalize().unwrap_or(normal);
                if direction.dot(normal) <= 0.0 {
                    return light; // scattered into the surface
                }
            }
            Material::Glass { ior } => {
                let ratio = if entering { 1.0 / ior } else { *ior };
                let cosine = -direction.dot(normal);
                let refracted = direction.refract(normal, ratio); // zero on total reflection
                let r0 = ((1.0 - ratio) / (1.0 + ratio)).powi(2);
                // Schlick's approximation needs the angle on the thinner side.
                let outside = if entering { cosine } else { -refracted.dot(normal) };
                let reflectance = r0 + (1.0 - r0) * (1.0 - outside).powi(5);
                direction = if refracted == DVec3::ZERO || rng.next() < reflectance {
                    direction.reflect(normal)
                } else {
                    refracted
                }
                .normalize();
            }
        }
    }
    light
}

fn nearest(scene: &Scene, origin: DVec3, direction: DVec3) -> Option<(f64, &Object)> {
    scene
        .objects
        .iter()
        .filter_map(|object| Some((hit(&object.shape, origin, direction)?, object)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Distance to the first hit in front of the origin. The direction must be normalized.
fn hit(shape: &Shape, origin: DVec3, direction: DVec3) -> Option<f64> {
    let (near, far) = match shape {
        Shape::Sphere { center, radius } => {
            let to_center = DVec3::from(*center) - origin;
            let middle = to_center.dot(direction);
            let half = (radius * radius - (to_center - middle * direction).length_squared()).sqrt();
            (middle - half, middle + half) // NaN on a miss, which fails the comparisons below
        }
        Shape::Box { min, max } => {
            let a = (DVec3::from(*min) - origin) / direction;
            let b = (DVec3::from(*max) - origin) / direction;
            (a.min(b).max_element(), a.max(b).min_element())
        }
    };
    if near > far {
        None
    } else if near > EPSILON {
        Some(near)
    } else if far > EPSILON {
        Some(far)
    } else {
        None
    }
}

/// The outward normal at a point on the surface.
fn normal(shape: &Shape, point: DVec3) -> DVec3 {
    match shape {
        Shape::Sphere { center, .. } => (point - DVec3::from(*center)).normalize(),
        Shape::Box { min, max } => {
            let (min, max) = (DVec3::from(*min), DVec3::from(*max));
            let faces = [
                (point.x - min.x, DVec3::NEG_X),
                (point.y - min.y, DVec3::NEG_Y),
                (point.z - min.z, DVec3::NEG_Z),
                (max.x - point.x, DVec3::X),
                (max.y - point.y, DVec3::Y),
                (max.z - point.z, DVec3::Z),
            ];
            let closest = faces.into_iter().min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
            closest.unwrap().1
        }
    }
}

/// SplitMix64. Seeded per row, so a scene always renders to the same image.
struct Rng(u64);

impl Rng {
    fn new(row: u64) -> Self {
        // Spread the seeds out: rows with neighbouring states would share random numbers.
        Self((row + 1).wrapping_mul(0xD1342543DE82EF95))
    }

    /// Uniform in 0..1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn on_sphere(&mut self) -> DVec3 {
        let z = 2.0 * self.next() - 1.0;
        let (sin, cos) = (TAU * self.next()).sin_cos();
        let r = (1.0 - z * z).sqrt();
        DVec3::new(r * cos, r * sin, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A scene seen from z = 5 under a uniform sky.
    fn scene(sky: f64, sun: serde_json::Value, objects: serde_json::Value) -> Scene {
        let scene: Scene = serde_json::from_value(json!({
            "camera": {"position": [0, 0, 5], "look_at": [0, 0, 0], "fov": 20},
            "sky": {"horizon": [sky, sky, sky], "zenith": [sky, sky, sky]},
            "sun": sun,
            "objects": objects,
        }))
        .unwrap();
        scene.validate().unwrap();
        scene
    }

    /// Under a uniform sky, surfaces that absorb nothing must be invisible.
    #[test]
    fn lossless_materials_conserve_energy() {
        for shape in [
            json!({"type": "sphere", "center": [0, 0, 0], "radius": 1}),
            json!({"type": "box", "min": [-1, -1, -1], "max": [1, 1, 1]}),
        ] {
            for material in [
                json!({"type": "diffuse", "color": [1, 1, 1]}),
                json!({"type": "metal", "color": [1, 1, 1], "roughness": 0}),
            ] {
                let objects = json!([{"shape": shape, "material": material}]);
                let pixels = render(&scene(0.5, json!(null), objects), 16, 16, 8);
                assert!(pixels.iter().all(|&p| p == 186), "{shape} {material}");
            }
        }
        // Glass may trap a few rays for longer than MAX_BOUNCES.
        let glass = json!([{
            "shape": {"type": "sphere", "center": [0, 0, 0], "radius": 1},
            "material": {"type": "glass", "ior": 1.5},
        }]);
        let pixels = render(&scene(0.5, json!(null), glass), 16, 16, 64);
        assert!(pixels.iter().all(|&p| p >= 180), "{pixels:?}");
    }

    #[test]
    fn sun_lights_surfaces_and_casts_shadows() {
        let sun = json!({"direction": [0, 0, 1], "color": [1, 1, 1]});
        let wall = json!({
            "shape": {"type": "box", "min": [-9, -9, -2], "max": [9, 9, -1]},
            "material": {"type": "diffuse", "color": [0.5, 0.5, 0.5]},
        });
        let lit = render(&scene(0.0, sun.clone(), json!([wall])), 4, 4, 4);
        assert!(lit.iter().all(|&p| p == 186), "{lit:?}");

        // Behind the camera, between the wall and the sun.
        let blocker = json!({
            "shape": {"type": "box", "min": [-9, -9, 6], "max": [9, 9, 7]},
            "material": {"type": "diffuse", "color": [0, 0, 0]},
        });
        let shadowed = render(&scene(0.0, sun, json!([wall, blocker])), 4, 4, 4);
        assert!(shadowed.iter().all(|&p| p == 0), "{shadowed:?}");
    }
}
