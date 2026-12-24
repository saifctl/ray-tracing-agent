---
name: ray-trace
description: Create, change or render a 3D scene with this repo's ray tracer. Use when the user describes something to see ray traced, asks to change a scene, or wants an image or the interactive window.
---

# Ray trace a scene

Run every command from the repo root. In `cargo run`, everything after `--` goes to the ray tracer.

1. Read `src/scene.rs` for the scene format and its limits, and `examples/spheres.json` for a sample.
2. Write the scene to `scenes/<name>.json`. To change an existing scene, edit its file.
3. Render a preview and look at the image with the Read tool:

   ```
   cargo run --release -- scenes/<name>.json scenes/<name>.png --preview
   ```

4. Compare the image with what the user asked for: framing, scale, lighting, colours, and objects
   that overlap or float. Fix the scene and preview it again until it matches.
5. Open the interactive window for the user. Run it in the background, because it only exits when
   they close it:

   ```
   cargo run --release -- scenes/<name>.json
   ```

   Left drag orbits, right drag pans, the wheel zooms, S saves the view and Esc quits.
6. Only if they want a final image, render 1920x1080 by leaving out `--preview`. It takes
   about nine times as long as the preview.

Colours are linear, so they look lighter on screen than their numbers suggest: 0.2 displays as a
mid grey. Go darker than feels natural.

To put a scene on a website, tell the user to open it on the published page and press Export. The
README lists the formats and attributes.

If a scene needs something the engine lacks, such as a new shape, tell the user before changing the
engine. Light and shapes live in both `src/render.rs` and the shader in
`web/ray-tracer.js`, so change both. After any change to `src/`, run `cargo test --release` and rebuild the browser version as
the README says.
