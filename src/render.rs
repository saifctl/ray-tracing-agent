//! A CPU path tracer: spheres and boxes, lit by a sky, an optional sun and light materials.

use std::f64::consts::TAU;
use std::ops::Range;
use std::sync::Mutex;

use glam::DVec3;

use crate::scene::{Camera, Material, Scene, Shape};
use crate::tree::Tree;

const MAX_BOUNCES: usize = 12;
/// Keeps a bounced ray from hitting the surface it starts on.
const EPSILON: f64 = 1e-4;

/// Renders to 8-bit sRGB. The scene must have passed `validate`.
pub fn render(scene: &Scene, width: usize, height: usize, samples: usize) -> Vec<u8> {
    let mut sums = vec![DVec3::ZERO; width * height];
    accumulate(scene, &Tree::new(&scene.objects), (width, height), 0, &mut sums, 0..samples);
    sums.iter().flat_map(|&sum| to_srgb(sum / samples as f64)).collect()
}

/// Adds samples to `sums`, which holds whole rows from `first_row` on, using every core.
pub fn accumulate(
    scene: &Scene,
    tree: &Tree,
    (width, height): (usize, usize),
    first_row: usize,
    sums: &mut [DVec3],
    samples: Range<usize>,
) {
    let position = DVec3::from(scene.camera.position);
    let (right, up, forward) = basis(&scene.camera);
    let half = (scene.camera.fov.to_radians() / 2.0).tan();

    let rows = Mutex::new(sums.chunks_mut(width).zip(first_row..));
    let work = || {
        loop {
            let Some((row, y)) = rows.lock().unwrap().next() else { break };
            for sample in samples.clone() {
                let mut rng = Rng::new(y, sample);
                for (x, sum) in row.iter_mut().enumerate() {
                    let u = (2.0 * (x as f64 + rng.next()) - width as f64) / height as f64;
                    let v = 1.0 - 2.0 * (y as f64 + rng.next()) / height as f64;
                    let direction = (forward + half * (u * right + v * up)).normalize();
                    *sum += trace(scene, tree, position, direction, &mut rng);
                }
            }
        }
    };
    // Browsers cannot start threads here: the web page runs one copy of the engine per core.
    if cfg!(target_arch = "wasm32") {
        return work();
    }
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            scope.spawn(&work);
        }
    });
}

/// The camera's right, up and forward directions.
pub fn basis(camera: &Camera) -> (DVec3, DVec3, DVec3) {
    let forward = (DVec3::from(camera.look_at) - DVec3::from(camera.position)).normalize();
    // The fallback is for looking straight up or down.
    let right = forward.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::X);
    (right, right.cross(forward), forward)
}

pub fn to_srgb(color: DVec3) -> [u8; 3] {
    let clamped = color.clamp(DVec3::ZERO, DVec3::ONE).to_array();
    clamped.map(|channel| (channel.powf(1.0 / 2.2) * 255.0).round() as u8)
}

/// The light arriving along one ray.
fn trace(
    scene: &Scene,
    tree: &Tree,
    mut origin: DVec3,
    mut direction: DVec3,
    rng: &mut Rng,
) -> DVec3 {
    let mut light = DVec3::ZERO;
    let mut throughput = DVec3::ONE;
    for _ in 0..MAX_BOUNCES {
        let Some((distance, object)) = tree.nearest(&scene.objects, origin, direction) else {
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
                    if cosine > 0.0 && !tree.is_blocked(&scene.objects, origin, to_sun) {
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

/// Distance to the first hit in front of the origin. The direction must be normalized.
pub fn hit(shape: &Shape, origin: DVec3, direction: DVec3) -> Option<f64> {
    let (near, far) = match shape {
        Shape::Sphere { center, radius } => {
            hit_sphere((*center).into(), *radius, origin, direction)?
        }
        // Where the ray is both inside the full sphere and in front of the flat back.
        Shape::Dome { center, direction: axis, radius, height } => {
            let axis = DVec3::from(*axis).normalize();
            let (middle, full_radius) = dome_sphere((*center).into(), axis, *radius, *height);
            let (near, far) = hit_sphere(middle, full_radius, origin, direction)?;
            let in_front = (origin - DVec3::from(*center)).dot(axis);
            let speed = direction.dot(axis);
            if speed > 0.0 {
                (near.max(-in_front / speed), far)
            } else if speed < 0.0 {
                (near, far.min(-in_front / speed))
            } else if in_front >= 0.0 {
                (near, far)
            } else {
                return None;
            }
        }
        Shape::Box { min, max } => {
            hit_box((*min).into(), (*max).into(), origin, direction.recip())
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

/// Where a line enters and leaves a box. It misses if it enters after it leaves.
pub fn hit_box(min: DVec3, max: DVec3, origin: DVec3, inverse_direction: DVec3) -> (f64, f64) {
    let a = (min - origin) * inverse_direction;
    let b = (max - origin) * inverse_direction;
    (a.min(b).max_element(), a.max(b).min_element())
}

/// Where a line enters and leaves a sphere.
fn hit_sphere(center: DVec3, radius: f64, origin: DVec3, direction: DVec3) -> Option<(f64, f64)> {
    let to_center = center - origin;
    let middle = to_center.dot(direction);
    let squared = radius * radius - (to_center - middle * direction).length_squared();
    (squared >= 0.0).then(|| (middle - squared.sqrt(), middle + squared.sqrt()))
}

/// Centre and radius of the sphere a dome is cut from.
fn dome_sphere(center: DVec3, axis: DVec3, radius: f64, height: f64) -> (DVec3, f64) {
    let full_radius = (radius * radius + height * height) / (2.0 * height);
    (center + (height - full_radius) * axis, full_radius)
}

/// The outward normal at a point on the surface.
fn normal(shape: &Shape, point: DVec3) -> DVec3 {
    match shape {
        Shape::Sphere { center, .. } => (point - DVec3::from(*center)).normalize(),
        Shape::Dome { center, direction, radius, height } => {
            let (center, axis) = (DVec3::from(*center), DVec3::from(*direction).normalize());
            let (middle, full_radius) = dome_sphere(center, axis, *radius, *height);
            let from_middle = point - middle;
            let to_back = (point - center).dot(axis).abs();
            if to_back < (from_middle.length() - full_radius).abs() {
                -axis
            } else {
                from_middle.normalize()
            }
        }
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

/// SplitMix64. Seeded per row and sample, so a scene always renders to the same image.
struct Rng(u64);

impl Rng {
    fn new(row: usize, sample: usize) -> Self {
        // Spread the seeds out: neighbouring states would share random numbers.
        Self((((sample as u64) << 32) + row as u64 + 1).wrapping_mul(0xD1342543DE82EF95))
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
            json!({"type": "dome", "center": [0, 0, 0], "direction": [1, 1, 2], "radius": 1, "height": 0.3}),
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
    #[test]
    fn dome_is_a_slice_of_a_sphere_with_a_flat_back() {
        let dome = Shape::Dome {
            center: [0.0; 3],
            direction: [0.0, 0.0, 2.0],
            radius: 1.0,
            height: 0.25,
        };
        let from_front = |x| hit(&dome, DVec3::new(x, 0.0, 5.0), DVec3::NEG_Z);
        let from_back = |x| hit(&dome, DVec3::new(x, 0.0, -5.0), DVec3::Z);
        assert!((from_front(0.0).unwrap() - 4.75).abs() < 1e-9);
        assert!((from_front(0.999).unwrap() - 5.0).abs() < 1e-2);
        assert!((from_back(0.5).unwrap() - 5.0).abs() < 1e-9);
        assert!(from_front(1.01).is_none() && from_back(1.01).is_none());

        assert_eq!(normal(&dome, DVec3::new(0.5, 0.0, 0.0)), DVec3::NEG_Z);
        assert!(normal(&dome, DVec3::new(0.0, 0.0, 0.25)).distance(DVec3::Z) < 1e-9);
        // The rim leans outwards, which is what gives a convex mirror its wide view.
        let rim = normal(&dome, DVec3::new(0.999, 0.0, 0.0005));
        assert!(rim.x > 0.4 && rim.z > 0.8, "{rim}");
    }

    /// The window renders in bands and passes, which must add up to the same image.
    #[test]
    fn bands_and_passes_match_a_single_render() {
        let ball = json!([{
            "shape": {"type": "sphere", "center": [0, 0, 0], "radius": 1},
            "material": {"type": "diffuse", "color": [0.8, 0.3, 0.1]},
        }]);
        let scene = scene(0.5, json!(null), ball);
        let tree = Tree::new(&scene.objects);
        let mut whole = vec![DVec3::ZERO; 8 * 6];
        accumulate(&scene, &tree, (8, 6), 0, &mut whole, 0..2);
        let mut parts = vec![DVec3::ZERO; 8 * 6];
        for sample in 0..2 {
            for (band, rows) in parts.chunks_mut(8 * 4).enumerate() {
                accumulate(&scene, &tree, (8, 6), band * 4, rows, sample..sample + 1);
            }
        }
        assert_eq!(whole, parts);
    }
}
