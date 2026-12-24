# ray-tracing-agent

A CPU ray tracer in Rust that you explore with the mouse, on the desktop or in the browser, and a
Claude Code skill that builds scenes for it from a description.

**[Try it in your browser](https://saifctl.github.io/ray-tracing-agent/web/)**

## Ask Claude for a scene

Open this folder in Claude Code and describe what you want, or call the skill by name:

```
/ray-trace three glass spheres on a dark table at sunset
```

Claude writes the scene, checks preview renders, fixes what is off, and opens it in the window. The
skill is in `.claude/skills/ray-trace/SKILL.md`.

## Use it yourself

You need Rust. Open a scene in the interactive window:

```
cargo run --release -- examples/spheres.json
```

The image is coarse while you move and sharpens when you stop.

| Input | Action |
|---|---|
| Left drag | Orbit |
| Right drag | Pan |
| Wheel | Zoom |
| S | Save this view as `view-<time>.png` and `.json` |
| Esc | Quit |

Add a PNG name to render an image instead: 1920x1080, or 640x360 with `--preview`.

```
cargo run --release -- examples/spheres.json spheres.png --preview
```

Always use `--release`: debug builds render many times slower.

## Run it in the browser

The engine also compiles to WebAssembly and runs on the visitor's own machine, one worker per core.
Build it once, then serve this folder and open http://localhost:8797/web/:

```
rustup target add wasm32-unknown-unknown
cargo rustc --release --lib --crate-type cdylib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/ray_tracing_agent.wasm web/
python -m http.server 8797 --bind 127.0.0.1
```

Any static host works, with no special headers. It needs the `web`, `scenes` and `examples` folders.
Every push to `main` publishes the site to GitHub Pages.

## What a scene can hold

- Shapes: spheres, axis-aligned boxes, and domes (convex mirrors, lenses, discs)
- Materials: diffuse, metal, glass and light
- Lighting: a sky gradient, an optional sun, and any object made of light

The format is defined in `src/scene.rs`.

## Test

```
cargo test --release
```

## License

[MIT](LICENSE)
