mod agent;
mod render;
mod scene;

use std::error::Error;
use std::fs;
use std::path::Path;

use scene::Scene;

const FINAL: (usize, usize, usize) = (1920, 1080, 64);
const USAGE: &str = "usage: ray-tracing-agent <description or scene.json> <output.png>";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = args.as_slice() else { return Err(USAGE.into()) };
    let output = Path::new(output);
    if output.extension().is_none_or(|extension| extension != "png") {
        return Err(USAGE.into());
    }

    let scene: Scene = if input.ends_with(".json") {
        serde_json::from_str(&fs::read_to_string(input)?)?
    } else {
        let client = anthropic::Client::from_env()?;
        let scene = agent::run(&client, input).await?.ok_or("Claude did not render a scene")?;
        // Saved before the slow final render, so the scene survives an interruption.
        fs::write(output.with_extension("json"), serde_json::to_string_pretty(&scene)?)?;
        scene
    };
    scene.validate()?;

    let (width, height, samples) = FINAL;
    eprintln!("rendering {width}x{height} at {samples} samples per pixel");
    fs::write(output, encode_png(&render::render(&scene, width, height, samples), width, height))?;
    eprintln!("wrote {}", output.display());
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
