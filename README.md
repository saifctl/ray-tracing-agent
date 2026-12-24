# ray-tracing-agent

A ray tracer you explore with the mouse, on the desktop or in the browser. It exports scenes as
components for your website, and a Claude Code skill builds scenes from a description.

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

## Put a scene on your website

Open the [live page](https://saifctl.github.io/ray-tracing-agent/web/), frame the view you want and
press **Export**. Choose a motion and one of three formats:

- **HTML**: a script tag and a `<ray-scene>` element to paste in any page
- **React**: a component file, which works with React 18 and 19
- **One file**: a page with everything inside, which works offline

```html
<script type="module" src="https://saifctl.github.io/ray-tracing-agent/web/ray-tracer.js"></script>
<ray-scene motion="sway" controls="drag" label="A red car in a corner mirror" scene='{...}'></ray-scene>
```

| Attribute | Values |
|---|---|
| `scene` | The scene as JSON |
| `motion` | `sway`, `spin`, `pointer` or `scroll`. Leave out for a still view |
| `controls` | `drag`, or `full` to also pan and zoom. Leave out for none |
| `label` | What the scene shows, for screen readers |

The element is 16:9 unless you size it with CSS. It pauses off screen, and stays still for visitors
who ask for reduced motion. Anything inside it, such as a picture, shows in browsers without WebGL 2.

HTML and React exports load the renderer from this site, so they change when it does. To avoid that,
host `ray-tracer.js` and `ray_tracing_agent.wasm` together on your own site.

## Work on the browser version

The visitor's graphics card traces the rays, in `web/ray-tracer.js`. The Rust engine, compiled to
WebAssembly, checks scenes, moves the camera and lays the scene out for the shader. Build it, then
serve this folder and open http://localhost:8797/web/:

```
rustup target add wasm32-unknown-unknown
cargo rustc --release --lib --crate-type cdylib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/ray_tracing_agent.wasm web/
python -m http.server 8797 --bind 127.0.0.1
```

The shader repeats the light rules of `src/render.rs`, so change both together. Every push to `main`
publishes the site to GitHub Pages.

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
