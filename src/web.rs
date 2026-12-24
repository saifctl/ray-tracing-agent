//! What the browser calls. `web/worker.js` is the other side.

use std::cell::RefCell;

use glam::DVec3;

use crate::camera;
use crate::render::{accumulate, to_srgb};
use crate::scene::{Camera, Scene};
use crate::tree::Tree;

#[derive(Default)]
struct State {
    scene: Option<Scene>,
    tree: Tree,
    /// Text passed in or out.
    text: Vec<u8>,
    sums: Vec<DVec3>,
    rgba: Vec<u8>,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

/// Resizes the text buffer and returns its address, keeping what fits.
#[unsafe(no_mangle)]
extern "C" fn text(length: usize) -> *mut u8 {
    STATE.with_borrow_mut(|state| {
        state.text.resize(length, 0);
        state.text.as_mut_ptr()
    })
}

/// Loads the scene in the text buffer. Returns 0, or the length of an error message left there.
#[unsafe(no_mangle)]
extern "C" fn load() -> usize {
    STATE.with_borrow_mut(|state| {
        let parsed = serde_json::from_slice::<Scene>(&state.text).map_err(|e| e.to_string());
        match parsed.and_then(|scene| scene.validate().map(|()| scene)) {
            Ok(scene) => {
                state.tree = Tree::new(&scene.objects);
                state.scene = Some(scene);
                0
            }
            Err(error) => {
                state.text = error.into_bytes();
                state.text.len()
            }
        }
    })
}

/// Writes the scene, seen from the current camera, to the text buffer and returns its length.
#[unsafe(no_mangle)]
extern "C" fn save() -> usize {
    STATE.with_borrow_mut(|state| {
        state.text = serde_json::to_vec_pretty(&state.scene).unwrap();
        state.text.len()
    })
}

#[unsafe(no_mangle)]
extern "C" fn orbit(dx: f64, dy: f64) {
    with_camera(|camera| camera::orbit(camera, dx, dy));
}

#[unsafe(no_mangle)]
extern "C" fn pan(dx: f64, dy: f64) {
    with_camera(|camera| camera::pan(camera, dx, dy));
}

#[unsafe(no_mangle)]
extern "C" fn zoom(factor: f64) {
    with_camera(|camera| camera::zoom(camera, factor));
}

fn with_camera(change: impl FnOnce(&mut Camera)) {
    STATE.with_borrow_mut(|state| {
        if let Some(scene) = &mut state.scene {
            change(&mut scene.camera);
        }
    });
}

/// Renders some rows as RGBA and returns their address. A `block` above 1 gives a quick image that
/// is that many times smaller, and must divide the other sizes. Call this with sample 0, 1, 2 and
/// so on: each call adds to the last and returns a cleaner image.
#[unsafe(no_mangle)]
extern "C" fn render(
    width: usize,
    height: usize,
    first_row: usize,
    rows: usize,
    block: usize,
    sample: usize,
) -> *const u8 {
    STATE.with_borrow_mut(|state| {
        let State { scene, tree, sums, rgba, .. } = state;
        let columns = width / block;
        let count = columns * (rows / block);
        rgba.clear();
        rgba.resize(count * 4, 255);
        let Some(scene) = scene else { return rgba.as_ptr() };

        sums.resize(width * height, DVec3::ZERO);
        let band = &mut sums[first_row * width..][..count];
        if sample == 0 {
            band.fill(DVec3::ZERO);
        }
        let size = (columns, height / block);
        accumulate(scene, tree, size, first_row / block, band, sample..sample + 1);
        for (pixel, sum) in rgba.chunks_mut(4).zip(band) {
            pixel[..3].copy_from_slice(&to_srgb(*sum / (sample + 1) as f64));
        }
        rgba.as_ptr()
    })
}
