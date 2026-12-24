mod viewer;

use std::error::Error;
use std::fs;

use ray_tracing_agent::render::render;
use ray_tracing_agent::scene::Scene;

const FINAL: (usize, usize, usize) = (1920, 1080, 64);
const PREVIEW: (usize, usize, usize) = (640, 360, 64);
const USAGE: &str = "usage: ray-tracing-agent <scene.json> [output.png [--preview]]
Without an output file, the scene opens in an interactive window.
--preview renders a small image quickly.";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (input, output) = match args[..] {
        [input] => (input, None),
        [input, output] if output.ends_with(".png") => (input, Some((output, FINAL))),
        [input, output, "--preview"] if output.ends_with(".png") => {
            (input, Some((output, PREVIEW)))
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };

    let text = fs::read_to_string(input).map_err(|e| format!("cannot read {input}: {e}"))?;
    let scene: Scene = serde_json::from_str(&text)?;
    scene.validate()?;

    let Some((output, (width, height, samples))) = output else { return viewer::run(scene) };
    eprintln!("rendering {width}x{height} at {samples} samples per pixel");
    fs::write(output, encode_png(&render(&scene, width, height, samples), width, height))?;
    eprintln!("wrote {output}");
    Ok(())
}

fn encode_png(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    // Writing to memory with a buffer of the right size cannot fail.
    encoder.write_header().unwrap().write_image_data(rgb).unwrap();
    bytes
}
