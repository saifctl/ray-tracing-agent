# ray-tracing-agent

Describe a scene in words and get a ray-traced image. Claude writes the scene, looks at a preview
render, fixes what is off, and repeats until the picture matches. The renderer is a CPU path tracer
written in Rust.

## Setup

You need Rust 1.94.1 or later, and access to the Claude API:

```
ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
```

API usage is billed to your Claude Console organization.

## Use

```
cargo run --release -- "three glass spheres on a dark table at sunset" sunset.png
```

This writes `sunset.png` (1920x1080) and `sunset.json`, the scene behind it. Edit the JSON and
render it again without calling Claude:

```
cargo run --release -- sunset.json sunset-2.png
```

There is a sample scene to try in `examples/spheres.json`. Always use `--release`: debug builds
render many times slower.

## What a scene can hold

- Shapes: spheres and axis-aligned boxes
- Materials: diffuse, metal, glass and light
- Lighting: a sky gradient, an optional sun, and any object made of light

The format is defined in `src/scene.rs`, which is also the tool schema Claude sees.

## Test

```
cargo test --release
```

The tests use a mock API, so they need no key.
