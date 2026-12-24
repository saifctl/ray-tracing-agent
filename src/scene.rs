//! The scene format. Doc comments here become the tool schema the model reads.

use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A 3D scene. Y is up and distances are in arbitrary units. Colours are linear RGB from 0 to 1.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub camera: Camera,
    pub sky: Sky,
    /// Leave out for night or indoor scenes lit by light materials.
    pub sun: Option<Sun>,
    /// Everything visible. There is no implicit floor: use a large box for the ground.
    pub objects: Vec<Object>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub position: [f64; 3],
    pub look_at: [f64; 3],
    /// Vertical field of view in degrees. 30 to 50 looks natural.
    pub fov: f64,
}

/// Background gradient. It also lights the scene, so use dark colours for night.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sky {
    pub horizon: [f64; 3],
    pub zenith: [f64; 3],
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sun {
    /// Vector pointing from the scene towards the sun.
    pub direction: [f64; 3],
    /// Brightness per channel. Around 1 to 3 for daylight.
    pub color: [f64; 3],
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub shape: Shape,
    pub material: Material,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    /// Axis-aligned box between two opposite corners. Every min must be below its max.
    Box { min: [f64; 3], max: [f64; 3] },
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Material {
    /// Matte surface.
    Diffuse { color: [f64; 3] },
    /// Reflective surface. Roughness 0 is a mirror, 1 is very blurry.
    Metal { color: [f64; 3], roughness: f64 },
    /// Clear refractive surface. Glass has an ior of 1.5, water 1.33.
    Glass { ior: f64 },
    /// Emits light. The colour may go above 1; small lights need 5 to 20 and render noisier.
    Light { color: [f64; 3] },
}

impl Scene {
    /// The model writes these values, so reject what the renderer cannot handle.
    pub fn validate(&self) -> Result<(), String> {
        let unit = |c: &[f64; 3]| c.iter().all(|x| (0.0..=1.0).contains(x));
        let positive = |c: &[f64; 3]| c.iter().all(|&x| x >= 0.0);

        if !(1.0..=170.0).contains(&self.camera.fov) {
            return Err("camera.fov must be between 1 and 170".into());
        }
        if self.camera.position == self.camera.look_at {
            return Err("camera.position and camera.look_at must differ".into());
        }
        if !positive(&self.sky.horizon) || !positive(&self.sky.zenith) {
            return Err("sky colours must not be negative".into());
        }
        if let Some(sun) = &self.sun {
            if sun.direction == [0.0; 3] {
                return Err("sun.direction must not be zero".into());
            }
            if !positive(&sun.color) {
                return Err("sun.color must not be negative".into());
            }
        }
        // shortcut: every ray tests every object, add a BVH before raising this limit.
        if self.objects.len() > 500 {
            return Err("at most 500 objects are supported".into());
        }
        for (i, object) in self.objects.iter().enumerate() {
            let shape_ok = match &object.shape {
                Shape::Sphere { radius, .. } => *radius > 0.0,
                Shape::Box { min, max } => DVec3::from(*min).cmplt(DVec3::from(*max)).all(),
            };
            if !shape_ok {
                return Err(format!("objects[{i}]: radius must be above 0 and box min below max"));
            }
            let material_ok = match &object.material {
                Material::Diffuse { color } => unit(color),
                Material::Metal { color, roughness } => {
                    unit(color) && (0.0..=1.0).contains(roughness)
                }
                Material::Glass { ior } => (1.0..=4.0).contains(ior),
                Material::Light { color } => positive(color),
            };
            if !material_ok {
                return Err(format!(
                    "objects[{i}]: colours and roughness must be 0 to 1 (lights may exceed 1), ior 1 to 4"
                ));
            }
        }
        Ok(())
    }
}
