//! What the browser calls. `web/ray-tracer.js` is the other side, and traces the rays.

use std::cell::RefCell;

use crate::scene::{Camera, Scene};
use crate::{camera, gpu};

#[derive(Default)]
struct State {
    scene: Option<Scene>,
    /// Text passed in or out.
    text: Vec<u8>,
    view: [f32; 28],
    objects: Vec<[f32; 4]>,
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
                state.objects = gpu::objects(&scene.objects);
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

/// Writes the camera, sky and sun for the shader and returns the address of the 28 numbers.
#[unsafe(no_mangle)]
extern "C" fn view() -> *const f32 {
    STATE.with_borrow_mut(|state| {
        state.view = state.scene.as_ref().map_or([0.0; 28], gpu::view);
        state.view.as_ptr()
    })
}

/// The address of the object tree and objects for the shader. `texels` gives the length.
#[unsafe(no_mangle)]
extern "C" fn objects() -> *const f32 {
    STATE.with_borrow(|state| state.objects.as_ptr().cast())
}

/// How many groups of four numbers `objects` holds.
#[unsafe(no_mangle)]
extern "C" fn texels() -> usize {
    STATE.with_borrow(|state| state.objects.len())
}
