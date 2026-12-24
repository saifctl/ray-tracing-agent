//! An interactive window: the mouse moves the camera, and the image sharpens while it rests.

use std::error::Error;
use std::fs;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use glam::DVec3;
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use ray_tracing_agent::camera::{orbit, pan, zoom};
use ray_tracing_agent::render::{accumulate, to_srgb};
use ray_tracing_agent::scene::Scene;
use ray_tracing_agent::tree::Tree;

const WIDTH: usize = 960;
const HEIGHT: usize = 540;
const TITLE: &str =
    "Ray tracer | left drag: orbit | right drag: pan | wheel: zoom | S: save | Esc: quit";
/// Rendering stops here, so a window left open does not keep every core busy.
const MAX_SAMPLES: usize = 512;
/// Rows per step. Small steps keep the mouse responsive in slow scenes.
const BAND: usize = 16;
const FRAME: Duration = Duration::from_millis(30);

pub fn run(mut scene: Scene) -> Result<(), Box<dyn Error>> {
    let mut window = Window::new(TITLE, WIDTH, HEIGHT, WindowOptions::default())?;
    window.set_target_fps(60);

    let tree = Tree::new(&scene.objects); // only the camera moves
    let mut screen = vec![0; WIDTH * HEIGHT];
    let mut sums = vec![DVec3::ZERO; WIDTH * HEIGHT];
    let (mut samples, mut row) = (0, 0);
    let mut block = 4; // size of the coarse pixels shown while moving
    let mut last_mouse = (0.0, 0.0);
    let mut moved = true;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let start = Instant::now();
        if moved {
            sums.fill(DVec3::ZERO);
            (samples, row) = (0, 0);
            draw_coarse(&scene, &tree, block, &mut screen);
            if start.elapsed() > FRAME {
                block = (block + 1).min(16);
            } else if start.elapsed() < FRAME / 3 {
                block = (block - 1).max(2);
            }
        }
        while samples < MAX_SAMPLES && start.elapsed() < FRAME {
            let pixels = row * WIDTH..(row + BAND).min(HEIGHT) * WIDTH;
            let band = &mut sums[pixels.clone()];
            accumulate(&scene, &tree, (WIDTH, HEIGHT), row, band, samples..samples + 1);
            for (pixel, sum) in screen[pixels].iter_mut().zip(band) {
                *pixel = pack(*sum / (samples + 1) as f64);
            }
            row += BAND;
            if row >= HEIGHT {
                (samples, row) = (samples + 1, 0);
            }
        }
        window.update_with_buffer(&screen, WIDTH, HEIGHT)?;

        // Pass keeps a drag going when the mouse leaves the window.
        let mouse = window.get_mouse_pos(MouseMode::Pass).unwrap_or(last_mouse);
        let (dx, dy) = ((mouse.0 - last_mouse.0) as f64, (mouse.1 - last_mouse.1) as f64);
        last_mouse = mouse;
        let dragged = (dx, dy) != (0.0, 0.0);
        moved = false;
        if dragged && window.get_mouse_down(MouseButton::Left) {
            orbit(&mut scene.camera, dx, dy);
            moved = true;
        } else if dragged && window.get_mouse_down(MouseButton::Right) {
            pan(&mut scene.camera, dx / HEIGHT as f64, dy / HEIGHT as f64);
            moved = true;
        }
        if let Some((_, wheel)) = window.get_scroll_wheel().filter(|scroll| scroll.1 != 0.0) {
            // One step per event: platforms disagree on how far a notch scrolls.
            zoom(&mut scene.camera, 0.9f64.powf(wheel.signum() as f64));
            moved = true;
        }

        if window.is_key_pressed(Key::S, KeyRepeat::No) {
            // Report a failed save and carry on: closing would lose the view.
            if let Err(error) = save(&scene, &screen) {
                eprintln!("could not save: {error}");
            }
        }
    }
    Ok(())
}

fn draw_coarse(scene: &Scene, tree: &Tree, block: usize, screen: &mut [u32]) {
    let (width, height) = (WIDTH.div_ceil(block), HEIGHT.div_ceil(block));
    let mut sums = vec![DVec3::ZERO; width * height];
    accumulate(scene, tree, (width, height), 0, &mut sums, 0..1);
    for (i, pixel) in screen.iter_mut().enumerate() {
        *pixel = pack(sums[i / WIDTH / block * width + i % WIDTH / block]);
    }
}

fn pack(color: DVec3) -> u32 {
    let [r, g, b] = to_srgb(color);
    u32::from_be_bytes([0, r, g, b])
}

/// Saves what the window shows, and the scene from this camera for a full-size render.
fn save(scene: &Scene, screen: &[u32]) -> Result<(), Box<dyn Error>> {
    let millis = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let (png, json) = (format!("view-{millis}.png"), format!("view-{millis}.json"));
    let rgb: Vec<u8> = screen.iter().flat_map(|p| p.to_be_bytes().into_iter().skip(1)).collect();
    fs::write(&png, crate::encode_png(&rgb, WIDTH, HEIGHT))?;
    fs::write(&json, serde_json::to_string_pretty(scene)?)?;
    eprintln!("saved {png} and {json}");
    Ok(())
}
