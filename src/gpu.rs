//! Lays a scene out as numbers for the shader in `web/ray-tracer.js`.

use glam::DVec3;

use crate::render::{basis, dome_sphere};
use crate::scene::{Material, Object, Scene, Shape};
use crate::tree::Tree;

/// Seven groups of four: position and lens, right, up, forward, sky, then the sun's direction. The
/// sun's three colour channels fill the spare places after the camera directions.
pub fn view(scene: &Scene) -> [f32; 28] {
    let (right, up, forward) = basis(&scene.camera);
    let lens = (scene.camera.fov.to_radians() / 2.0).tan();
    let (sun, light) = match &scene.sun {
        Some(sun) => (DVec3::from(sun.direction).normalize().to_array(), sun.color),
        None => ([0.0, 1.0, 0.0], [0.0; 3]),
    };
    let sky = &scene.sky;
    let rows = [
        pack(scene.camera.position, lens),
        pack(right.to_array(), light[0]),
        pack(up.to_array(), light[1]),
        pack(forward.to_array(), light[2]),
        pack(sky.horizon, 0.0),
        pack(sky.zenith, 0.0),
        pack(sun, 0.0),
    ];
    let mut numbers = [0.0; 28];
    numbers.as_chunks_mut::<4>().0.copy_from_slice(&rows);
    numbers
}

/// Texels per row of the object texture. The shader reads the same layout.
const STRIDE: usize = 5;

/// One row per tree node: its box with the row to skip to and its kind, then two texels of shape
/// and one of material.
pub fn objects(objects: &[Object]) -> Vec<[f32; 4]> {
    let mut texels = Vec::new();
    for node in Tree::new(objects).0 {
        let mut kind = 0.0; // a group
        let mut rest = [[0.0; 4]; STRIDE - 2];
        if let Some(object) = node.object.map(|index| &objects[index]) {
            let shape = match &object.shape {
                Shape::Sphere { center, radius } => {
                    rest[0] = pack(*center, *radius);
                    1
                }
                Shape::Box { .. } => 2, // the same as the node's box
                Shape::Dome { center, direction, radius, height } => {
                    let (center, axis) = (DVec3::from(*center), DVec3::from(*direction).normalize());
                    let (middle, full_radius) = dome_sphere(center, axis, *radius, *height);
                    rest[0] = pack(middle.to_array(), full_radius);
                    rest[1] = pack(axis.to_array(), center.dot(axis));
                    3
                }
            };
            let (material, color, extra) = match &object.material {
                Material::Diffuse { color } => (0, *color, 0.0),
                Material::Metal { color, roughness } => (1, *color, *roughness),
                Material::Glass { ior } => (2, [1.0; 3], *ior),
                Material::Light { color } => (3, *color, 0.0),
            };
            rest[2] = pack(color, extra);
            kind = f64::from(shape + 4 * material);
        }
        texels.push(pack(node.min.to_array(), node.skip as f64));
        texels.push(pack(node.max.to_array(), kind));
        texels.extend(rest);
    }
    texels
}

fn pack([x, y, z]: [f64; 3], w: f64) -> [f32; 4] {
    [x as f32, y as f32, z as f32, w as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_object_gets_a_row_the_shader_can_reach() {
        let scene: Scene =
            serde_json::from_str(include_str!("../scenes/corner-mirror.json")).unwrap();
        let texels = objects(&scene.objects);
        let rows: Vec<_> = texels.chunks(STRIDE).collect();
        let kinds: Vec<_> = rows.iter().map(|row| row[1][3] as u32).collect();
        assert_eq!(kinds.iter().filter(|&&kind| kind > 0).count(), scene.objects.len());
        assert!(kinds.contains(&(3 + 4)), "the mirror is a metal dome");
        for (i, row) in rows.iter().enumerate() {
            assert!((i + 1..=rows.len()).contains(&(row[0][3] as usize)), "row {i} skips wrongly");
        }
        // The smallest texture height WebGL 2 promises, for the most objects a scene may have.
        assert!(2 * 500 - 1 <= 2048);

        let numbers = view(&scene);
        assert_eq!(numbers[..3], scene.camera.position.map(|x| x as f32));
        assert!(numbers.iter().all(|x| x.is_finite()));
    }
}
