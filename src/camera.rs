//! Mouse movements that turn into camera movements.

use glam::DVec3;

use crate::render::basis;
use crate::scene::Camera;

/// Turns the camera around the point it looks at. The scene follows the mouse, moved in pixels.
pub fn orbit(camera: &mut Camera, dx: f64, dy: f64) {
    const RADIANS_PER_PIXEL: f64 = 0.006;
    let target = DVec3::from(camera.look_at);
    let offset = DVec3::from(camera.position) - target;
    let distance = offset.length();
    let yaw = offset.x.atan2(offset.z) - dx * RADIANS_PER_PIXEL;
    // Stop short of the poles, where the view would flip.
    let pitch = ((offset.y / distance).clamp(-1.0, 1.0).asin() + dy * RADIANS_PER_PIXEL)
        .clamp(-1.55, 1.55);
    let direction = DVec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
    camera.position = (target + distance * direction).into();
}

/// Slides the camera sideways, so the point it looks at stays under the mouse.
/// Distances are fractions of the view height.
pub fn pan(camera: &mut Camera, dx: f64, dy: f64) {
    let (right, up, _) = basis(camera);
    let (position, target) = (DVec3::from(camera.position), DVec3::from(camera.look_at));
    let view_height = 2.0 * position.distance(target) * (camera.fov.to_radians() / 2.0).tan();
    let shift = (dy * up - dx * right) * view_height;
    camera.position = (position + shift).into();
    camera.look_at = (target + shift).into();
}

/// Scales the distance to the point the camera looks at.
pub fn zoom(camera: &mut Camera, factor: f64) {
    let target = DVec3::from(camera.look_at);
    let offset = DVec3::from(camera.position) - target;
    let distance = (offset.length() * factor).clamp(0.01, 10_000.0);
    camera.position = (target + offset.normalize() * distance).into();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera { position: [1.0, 2.0, 8.0], look_at: [1.0, 0.0, 0.0], fov: 40.0 }
    }

    fn distance(camera: &Camera) -> f64 {
        DVec3::from(camera.position).distance(camera.look_at.into())
    }

    #[test]
    fn mouse_moves_the_camera_as_expected() {
        let start = camera();

        let mut orbited = camera();
        orbit(&mut orbited, 100.0, 0.0);
        assert!(orbited.position[0] < start.position[0]);
        assert!((distance(&orbited) - distance(&start)).abs() < 1e-9);
        orbit(&mut orbited, 0.0, 1e6); // far past the top
        let (right, up, _) = basis(&orbited);
        assert!(up.y > 0.0 && right.is_finite(), "flipped over");

        let mut panned = camera();
        pan(&mut panned, 0.2, 0.0);
        assert!(panned.look_at[0] < start.look_at[0]);
        assert!((distance(&panned) - distance(&start)).abs() < 1e-9);

        let mut zoomed = camera();
        zoom(&mut zoomed, 0.9);
        assert!((distance(&zoomed) - 0.9 * distance(&start)).abs() < 1e-9);
        for _ in 0..1000 {
            zoom(&mut zoomed, 0.9);
        }
        assert!(distance(&zoomed) > 0.0);
    }
}
