// <ray-scene scene="{...}">: a ray traced scene, drawn by the visitor's graphics card.
//
//   motion    sway, spin, pointer or scroll. Leave out for a still camera.
//   controls  drag, or full to also pan and zoom. Leave out for no interaction.
//   label     What the scene shows, for screen readers.
//
// Anything inside the element shows if the scene cannot, such as a picture for old browsers.
// It sends "progress" events with the samples per pixel, and "problem" events with a message.

const ENGINE = new URL("ray_tracing_agent.wasm", import.meta.url).href;

const MAX_SAMPLES = 512; // then rest
const MAX_PIXELS = 1_000_000;
const SCALES = [1, 0.8, 0.64, 0.5, 0.4, 0.32, 0.25]; // of the full width, while the camera moves
const SETTLE = 120; // ms without a move before drawing at full size

const VERTEX = `#version 300 es
void main() { gl_Position = vec4(gl_VertexID == 1 ? 3 : -1, gl_VertexID == 2 ? 3 : -1, 0, 1); }`;

const HEAD = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
out vec4 result;
uniform vec2 size;
`;

// The same path tracer as src/render.rs. The layout of view and objects is in src/gpu.rs.
const TRACE = `${HEAD}
uniform sampler2D objects;
uniform int count;
uniform uint seed;
uniform bool moving;
uniform vec4 view[7];

uint state;
float random() {
  state = state * 747796405u + 2891336453u;
  uint word = ((state >> ((state >> 28) + 4u)) ^ state) * 277803737u;
  return float(((word >> 22) ^ word) >> 8) / 16777216.0;
}
vec3 on_sphere() {
  float z = 2.0 * random() - 1.0, angle = 6.2831853 * random();
  return vec3(sqrt(max(0.0, 1.0 - z * z)) * vec2(cos(angle), sin(angle)), z);
}
vec3 direction_or(vec3 v, vec3 fallback) {
  float size = length(v);
  return size > 1e-6 ? v / size : fallback;
}

// Distance to the nearest object, or -1. With any set, the first object found will do.
float search(vec3 origin, vec3 direction, bool any_hit, out vec3 normal, out int found) {
  vec3 inverse = 1.0 / (direction + vec3(equal(direction, vec3(0))) * 1e-12);
  float best = 1e30;
  found = -1;
  int i = 0;
  while (i < count) {
    vec4 low = texelFetch(objects, ivec2(0, i), 0), high = texelFetch(objects, ivec2(1, i), 0);
    vec3 a = (low.xyz - origin) * inverse, b = (high.xyz - origin) * inverse;
    vec3 enter = min(a, b), leave = max(a, b);
    float near = max(max(enter.x, enter.y), enter.z), far = min(min(leave.x, leave.y), leave.z);
    if (near > far || far < 0.0 || near > best) { i = int(low.w); continue; }

    int shape = int(high.w) & 3;
    if (shape != 0) {
      bool hit = true;
      float back = -1.0; // where the ray crosses a dome's flat back
      vec4 ball = vec4(0), plane = vec4(0);
      if (shape != 2) {
        ball = texelFetch(objects, ivec2(2, i), 0);
        vec3 to_center = ball.xyz - origin;
        float middle = dot(to_center, direction);
        vec3 aside = to_center - middle * direction;
        float squared = ball.w * ball.w - dot(aside, aside);
        hit = squared >= 0.0;
        float half_way = sqrt(max(squared, 0.0));
        near = middle - half_way;
        far = middle + half_way;
        if (shape == 3) {
          plane = texelFetch(objects, ivec2(3, i), 0);
          float in_front = dot(origin, plane.xyz) - plane.w, speed = dot(direction, plane.xyz);
          if (speed != 0.0) back = -in_front / speed;
          else hit = hit && in_front >= 0.0;
          if (speed > 0.0) near = max(near, back);
          if (speed < 0.0) far = min(far, back);
        }
      }
      float t = near > 1e-5 ? near : far;
      if (hit && near <= far && t > 1e-5 && t < best) {
        best = t;
        found = i;
        if (any_hit) return best;
        if (shape == 2) {
          normal = t == near ? -sign(direction) * vec3(equal(enter, vec3(near)))
                             : sign(direction) * vec3(equal(leave, vec3(far)));
          normal = normalize(normal); // two faces at once on an edge
        } else {
          normal = shape == 3 && t == back ? -plane.xyz
                                           : normalize(origin + t * direction - ball.xyz);
        }
      }
    }
    i++;
  }
  return found < 0 ? -1.0 : best;
}

// Light arriving along a ray, and how far away the image it shows seems to be.
vec4 trace(vec3 origin, vec3 direction) {
  vec3 light = vec3(0), throughput = vec3(1);
  vec3 sun = vec3(view[1].w, view[2].w, view[3].w);
  vec3 to_sun = view[6].xyz;
  float depth = 0.0;
  bool seen = false; // depth is final
  for (int bounce = 0; bounce < 12; bounce++) {
    if (bounce > 2) { // drop most dim paths, and brighten the rest to make up for them
      float keep = min(1.0, max(max(throughput.r, throughput.g), throughput.b));
      if (random() >= keep) break;
      throughput /= keep;
    }
    vec3 outward;
    int i;
    float t = search(origin, direction, false, outward, i);
    if (i < 0) {
      if (!seen) depth += 10000.0;
      vec3 sky = mix(view[4].xyz, view[5].xyz, sqrt(max(direction.y, 0.0)));
      return vec4(light + throughput * sky, depth);
    }
    if (!seen) depth += t;
    origin += t * direction;
    bool entering = dot(direction, outward) < 0.0;
    vec3 normal = entering ? outward : -outward;
    int material = int(texelFetch(objects, ivec2(1, i), 0).w) >> 2;
    vec4 color = texelFetch(objects, ivec2(4, i), 0);
    // Keeps a bounced ray from hitting the surface it starts on.
    vec3 lift = normal * 1e-4 * max(1.0, max(max(abs(origin.x), abs(origin.y)), abs(origin.z)));
    seen = seen || material != 1 || color.w > 0.1;

    if (material == 3) return vec4(light + throughput * color.rgb, depth);
    if (material == 0) {
      throughput *= color.rgb;
      origin += lift;
      float cosine = dot(normal, to_sun);
      vec3 unused;
      int blocker;
      if (cosine > 0.0 && sun != vec3(0) && search(origin, to_sun, true, unused, blocker) < 0.0) {
        light += throughput * sun * cosine;
      }
      direction = direction_or(normal + on_sphere(), normal);
    } else if (material == 1) {
      throughput *= color.rgb;
      origin += lift;
      direction = direction_or(reflect(direction, normal) + color.w * on_sphere(), normal);
      if (dot(direction, normal) <= 0.0) break;
    } else {
      float ratio = entering ? 1.0 / color.w : color.w;
      vec3 refracted = refract(direction, normal, ratio); // zero on total reflection
      float r0 = pow((1.0 - ratio) / (1.0 + ratio), 2.0);
      float outside = entering ? -dot(direction, normal) : -dot(refracted, normal);
      float reflectance = r0 + (1.0 - r0) * pow(clamp(1.0 - outside, 0.0, 1.0), 5.0);
      bool mirrored = refracted == vec3(0) || random() < reflectance;
      direction = normalize(mirrored ? reflect(direction, normal) : refracted);
      origin += mirrored ? lift : -lift;
    }
  }
  return vec4(light, depth);
}

void main() {
  uvec2 pixel = uvec2(gl_FragCoord.xy);
  state = (pixel.x + pixel.y * 4096u) * 1664525u + seed * 1013904223u;
  random();
  state ^= seed * 2654435769u;
  // One offset for the whole image while moving, because one per pixel tears the edges.
  vec2 offset = moving ? fract(float(seed & 1023u) * vec2(0.7548777, 0.5698403)) : vec2(random(), random());
  vec2 at = floor(gl_FragCoord.xy) + offset;
  vec2 uv = (2.0 * at - size) / size.y * view[0].w;
  result = trace(view[0].xyz, normalize(view[3].xyz + uv.x * view[1].xyz + uv.y * view[2].xyz));
}`;

// Mixes a new image into the ones before it. While the camera moves, each pixel first looks up
// where it was in the last image, and drops what no longer fits.
const MIX = `${HEAD}
uniform sampler2D fresh, history;
uniform vec4 view[7], last_view[7];
uniform float share;
uniform bool moving;

void main() {
  ivec2 pixel = ivec2(gl_FragCoord.xy);
  vec4 now = texelFetch(fresh, pixel, 0);
  vec2 uv = gl_FragCoord.xy / size;
  if (!moving) {
    result = share < 1.0 ? mix(texture(history, uv), now, share) : now;
    return;
  }

  vec3 total = vec3(0), squares = vec3(0), smooth_total = vec3(0);
  float weights = 0.0, nearest = now.a, farthest = now.a;
  for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) {
    vec4 near = texelFetch(fresh, clamp(pixel + ivec2(x, y), ivec2(0), ivec2(size) - 1), 0);
    near.rgb = min(near.rgb, vec3(4)); // one very bright pixel must not spread
    if (abs(x) < 2 && abs(y) < 2) {
      nearest = min(nearest, near.a);
      farthest = max(farthest, near.a);
    }
    total += near.rgb;
    squares += near.rgb * near.rgb;
    float weight = abs(near.a - now.a) < 0.05 * now.a ? 1.0 : 0.02;
    smooth_total += near.rgb * weight;
    weights += weight;
  }
  vec3 mean = total / 25.0;
  vec3 spread = 1.25 * sqrt(max(squares / 25.0 - mean * mean, 0.0)) + 0.01;

  vec2 lens = (2.0 * gl_FragCoord.xy - size) / size.y * view[0].w;
  vec3 direction = normalize(view[3].xyz + lens.x * view[1].xyz + lens.y * view[2].xyz);
  vec3 from_last = view[0].xyz + now.a * direction - last_view[0].xyz;
  float ahead = dot(from_last, last_view[3].xyz);
  vec2 on_last = vec2(dot(from_last, last_view[1].xyz), dot(from_last, last_view[2].xyz));
  vec2 last_uv = 0.5 + 0.5 * on_last / (ahead * last_view[0].w) * vec2(size.y / size.x, 1);
  vec4 before = texture(history, last_uv);
  float distance_then = length(from_last);
  bool known = share < 1.0 && ahead > 0.0 && last_uv == clamp(last_uv, 0.0, 1.0)
    // On an edge the last image may have caught either side.
    && before.a > nearest * distance_then / now.a * 0.9
    && before.a < farthest * distance_then / now.a * 1.1;
  vec3 color = known
    ? mix(clamp(before.rgb, mean - spread, mean + spread), min(now.rgb, vec3(4)), share)
    : smooth_total / weights;
  result = vec4(color, now.a);
}`;

const SHOW = `${HEAD}
uniform sampler2D image;
void main() {
  vec3 color = clamp(texture(image, gl_FragCoord.xy / size).rgb, 0.0, 1.0);
  result = vec4(pow(color, vec3(1.0 / 2.2)), 1);
}`;

let compiled;
function compileEngine() {
  compiled ??= fetch(ENGINE).then(async (response) => {
    if (!response.ok) throw new Error("the engine file is missing");
    return WebAssembly.compile(await response.arrayBuffer());
  });
  compiled.catch(() => (compiled = undefined)); // so another try can work
  return compiled;
}

class RayScene extends HTMLElement {
  static observedAttributes = ["scene", "motion", "controls", "label"];

  #engine; #canvas; #gl; #programs; #texture; #fresh; #images;
  #visible = false;
  #loop = 0;
  #life = 0; // grows on every connect and disconnect, to drop work started before
  #budget = 150_000; // pixels this graphics card can trace per frame
  #growth = 1.2; // how fast to look for more, until the first slow frame
  #samples = 0;
  #seed = 0;
  #row = 0; // how much of the next image is traced
  #rows = 0;
  #movedAt = -Infinity;
  #changed = false; // the view differs from the last image
  #lastView = new Float32Array(28);
  #fence; #sentAt = 0;
  #offset = [0, 0]; // how far motion has turned the camera, in pixels of dragging
  #pointer = [0, 0];
  #time = 0; #lastFrame = 0;
  #pointers = new Map();
  #observers = [];

  constructor() {
    super();
    this.attachShadow({ mode: "open" }).innerHTML = `<style>
      :host { display: block; position: relative; overflow: hidden; aspect-ratio: 16 / 9; }
      :host([hidden]) { display: none; }
      canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
      canvas:focus-visible { outline: 2px solid #ff8a3d; outline-offset: -2px; }
      :host([controls]) canvas { cursor: grab; touch-action: pan-y; }
      :host([controls=full]) canvas { touch-action: none; }
      :host([controls]) canvas:active { cursor: grabbing; }
    </style><slot></slot><canvas role="img"></canvas>`;
    this.#canvas = this.shadowRoot.querySelector("canvas");
    this.#listen();
  }

  async connectedCallback() {
    const life = ++this.#life;
    try {
      const module = await compileEngine();
      if (life !== this.#life) return;
      this.#engine = (await WebAssembly.instantiate(module, {})).exports;
      if (life !== this.#life) return;
      this.#setUp();
    } catch (error) {
      if (life === this.#life) this.#fail(`Could not start: ${error.message}`);
      return;
    }
    this.#load();
    const seen = new IntersectionObserver(([entry]) => {
      this.#visible = entry.isIntersecting;
      this.#wake();
    });
    seen.observe(this);
    const resized = new ResizeObserver(() => this.#resize());
    resized.observe(this);
    this.#observers = [seen, resized];
    addEventListener("pointermove", this.#follow, { passive: true });
  }

  disconnectedCallback() {
    this.#life++;
    cancelAnimationFrame(this.#loop);
    this.#loop = 0;
    this.#observers.forEach((observer) => observer.disconnect());
    removeEventListener("pointermove", this.#follow);
    this.#release();
    this.#engine = undefined;
  }

  attributeChangedCallback(name) {
    if (name === "scene") return this.#load();
    this.#canvas.setAttribute("aria-label", this.getAttribute("label") ?? "Ray traced scene");
    if (this.hasAttribute("controls")) this.#canvas.tabIndex = 0;
    else this.#canvas.removeAttribute("tabindex");
    if (name === "motion") {
      this.#time = 0;
      this.#pointer = [0, 0];
    }
    this.#wake();
  }

  /** The scene as JSON text, seen from the current camera. */
  save() {
    const length = this.#engine.save();
    return new TextDecoder().decode(new Uint8Array(this.#engine.memory.buffer, this.#engine.text(length), length));
  }

  /** The current picture as a PNG blob. */
  image() {
    this.#show(); // the browser may have dropped what was on the canvas
    return new Promise((resolve) => this.#canvas.toBlob(resolve));
  }

  #load() {
    const scene = this.getAttribute("scene");
    if (!this.#engine || !scene) return;
    const bytes = new TextEncoder().encode(scene);
    const address = this.#engine.text(bytes.length);
    new Uint8Array(this.#engine.memory.buffer, address, bytes.length).set(bytes);
    const failed = this.#engine.load();
    if (failed) {
      const error = new Uint8Array(this.#engine.memory.buffer, this.#engine.text(failed), failed);
      this.#say("problem", `This scene has a problem: ${new TextDecoder().decode(error)}`);
      return; // the engine kept the scene before
    }
    this.#samples = 0;
    this.#row = 0;
    this.#offset = [0, 0];
    this.#time = 0;
    this.#movedAt = -Infinity;
    this.#changed = false;
    this.#upload();
    this.#say("loaded");
    this.#wake();
  }

  #say(name, detail) {
    this.dispatchEvent(new CustomEvent(name, { detail }));
  }

  #fail(message) {
    this.#canvas.hidden = true; // shows what is inside the element
    this.#say("problem", message);
  }

  #setUp() {
    const gl = this.#canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, powerPreference: "high-performance" });
    if (!gl) throw new Error("this browser has no WebGL 2");
    const precise = gl.getExtension("EXT_color_buffer_float") && gl.getExtension("OES_texture_float_linear");
    if (!precise && !gl.getExtension("EXT_color_buffer_float") && !gl.getExtension("EXT_color_buffer_half_float")) {
      throw new Error("this graphics card cannot draw to float textures");
    }
    this.#gl = gl;
    const program = (source) => {
      const made = gl.createProgram();
      for (const [type, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, source]]) {
        const shader = gl.createShader(type);
        gl.shaderSource(shader, text);
        gl.compileShader(shader);
        gl.attachShader(made, shader);
      }
      gl.linkProgram(made);
      if (!gl.getProgramParameter(made, gl.LINK_STATUS) && !gl.isContextLost()) {
        const logs = gl.getAttachedShaders(made).map((shader) => gl.getShaderInfoLog(shader));
        throw new Error([...logs, gl.getProgramInfoLog(made)].filter(Boolean).join(" "));
      }
      return { made, at: (name) => gl.getUniformLocation(made, name) };
    };
    const target = () => {
      const texture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, texture);
      for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE);
      for (const filter of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, filter, gl.LINEAR);
      const buffer = gl.createFramebuffer();
      const made = { texture, buffer, width: 0, height: 0 };
      made.fit = (width, height) => {
        if (made.width === width && made.height === height) return;
        gl.bindTexture(gl.TEXTURE_2D, texture);
        if (precise) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, width, height, 0, gl.RGBA, gl.FLOAT, null);
        else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.HALF_FLOAT, null);
        gl.bindFramebuffer(gl.FRAMEBUFFER, buffer);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
        Object.assign(made, { width, height });
      };
      made.fit(1, 1);
      return made;
    };
    this.#programs = { trace: program(TRACE), mix: program(MIX), show: program(SHOW) };
    this.#fresh = target();
    this.#images = [target(), target()]; // the last finished image, and the next
    this.#texture = gl.createTexture();
    this.#fence = undefined;
    this.#canvas.hidden = false;
    this.#resize();
  }

  #release() {
    const gl = this.#gl;
    if (!gl) return;
    this.#gl = undefined;
    // A fresh canvas, because a canvas keeps its lost context for good.
    const next = this.#canvas.cloneNode();
    this.#canvas.replaceWith(next);
    this.#canvas = next;
    this.#listen();
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }

  #upload() {
    const gl = this.#gl;
    if (!gl) return;
    const { memory, objects, texels } = this.#engine;
    const count = texels();
    const data = new Float32Array(memory.buffer, objects(), count * 4);
    gl.bindTexture(gl.TEXTURE_2D, this.#texture);
    if (count) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 5, count / 5, 0, gl.RGBA, gl.FLOAT, data);
    for (const filter of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, filter, gl.NEAREST);
    this.#rows = count / 5;
  }

  #resize() {
    const dots = this.clientWidth * this.clientHeight * devicePixelRatio ** 2;
    const scale = devicePixelRatio * Math.min(1, Math.sqrt(MAX_PIXELS / dots));
    const [width, height] = [this.clientWidth, this.clientHeight].map((side) => Math.max(1, Math.round(side * scale)));
    if (!this.#gl || (this.#canvas.width === width && this.#canvas.height === height)) return;
    Object.assign(this.#canvas, { width, height });
    this.#samples = 0;
    this.#row = 0;
    this.#wake();
  }

  #wake() {
    if (!this.#loop && this.#gl && this.#visible) {
      this.#lastFrame = performance.now();
      this.#loop = requestAnimationFrame(this.#tick);
    }
  }

  #tick = (now) => {
    this.#loop = 0;
    const gl = this.#gl;
    if (!gl || !this.#visible || gl.isContextLost()) return;
    this.#move(Math.min(100, now - this.#lastFrame) / 1000);
    this.#lastFrame = now;

    // Wait for the last piece of work, so a slow graphics card drops frames but never lags.
    if (this.#fence) {
      if (gl.clientWaitSync(this.#fence, 0, 0) === gl.TIMEOUT_EXPIRED) {
        this.#loop = requestAnimationFrame(this.#tick);
        return;
      }
      gl.deleteSync(this.#fence);
      this.#fence = undefined;
      const time = now - this.#sentAt;
      if (time > 28) {
        this.#budget = Math.max(20_000, this.#budget * 0.8);
        this.#growth = 1.01;
      } else if (time < 20) this.#budget = Math.min(8_000_000, this.#budget * this.#growth);
    }
    if (this.#rows !== undefined && (this.#changed || this.#samples < MAX_SAMPLES)) this.#draw(now);
    if (this.#fence || this.#isMoving()) this.#loop = requestAnimationFrame(this.#tick);
  };

  #draw(now) {
    const gl = this.#gl;
    if (this.#changed) this.#movedAt = now;
    const moving = now - this.#movedAt < SETTLE;
    const { width: fullWidth, height: fullHeight } = this.#canvas;
    const scale = !moving ? 1
      : SCALES.find((scale) => scale * scale * fullWidth * fullHeight <= this.#budget) ?? SCALES.at(-1);
    const [width, height] = [fullWidth, fullHeight].map((side) => Math.max(1, Math.round(side * scale)));
    const start = moving || this.#fresh.width !== width || this.#fresh.height !== height ? 0 : this.#row;
    const rows = moving ? height : Math.min(height - start, Math.ceil(this.#budget / width));
    const view = new Float32Array(this.#engine.memory.buffer, this.#engine.view(), 28);
    if (moving) this.#samples = Math.min(this.#samples, 9);

    this.#pass("trace", this.#fresh, width, height, start, rows, (at) => {
      if (!start) this.#seed++;
      gl.uniform1ui(at("seed"), this.#seed);
      gl.uniform1i(at("count"), this.#rows);
      gl.uniform1i(at("moving"), Number(moving));
      gl.uniform4fv(at("view"), view);
      this.#bind(0, this.#texture, at("objects"));
    });
    this.#row = start + rows;
    if (this.#row === height) {
      const [last, next] = this.#images;
      this.#pass("mix", next, width, height, 0, height, (at) => {
        gl.uniform1f(at("share"), 1 / (this.#samples + 1));
        gl.uniform1i(at("moving"), Number(moving));
        gl.uniform4fv(at("view"), view);
        gl.uniform4fv(at("last_view"), this.#lastView);
        this.#bind(0, this.#fresh.texture, at("fresh"));
        this.#bind(1, last.texture, at("history"));
      });
      this.#images = [next, last];
      this.#lastView.set(view);
      this.#row = 0;
      this.#samples++;
      this.#show();
      this.#say("progress", moving ? 0 : this.#samples);
    }
    this.#changed = false;
    this.#fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    this.#sentAt = now;
    gl.flush();
  }

  #show() {
    const { width, height } = this.#canvas;
    this.#pass("show", undefined, width, height, 0, height, (at) => this.#bind(0, this.#images[0].texture, at("image")));
  }

  #pass(name, target, width, height, start, rows, fill) {
    const gl = this.#gl;
    const { made, at } = this.#programs[name];
    target?.fit(width, height);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target?.buffer ?? null);
    gl.viewport(0, 0, width, height);
    gl.enable(gl.SCISSOR_TEST);
    gl.scissor(0, start, width, rows);
    gl.useProgram(made);
    gl.uniform2f(at("size"), width, height);
    fill(at);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  #bind(unit, texture, location) {
    const gl = this.#gl;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.uniform1i(location, unit);
    gl.activeTexture(gl.TEXTURE0);
  }

  #isMoving() {
    const motion = this.getAttribute("motion");
    return !!motion && motion !== "none" && !matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  // Turns the camera to where the motion wants it, on top of any dragging.
  #move(seconds) {
    if (!this.#engine) return;
    let [x, y] = this.#offset;
    if (this.#isMoving()) {
      this.#time += seconds;
      const ease = 1 - Math.exp(-5 * seconds);
      const box = this.getBoundingClientRect();
      const goal = {
        sway: () => [45 * Math.sin(this.#time * 0.6), 12 * Math.sin(this.#time * 0.43)],
        spin: () => [this.#time * 40, 0],
        pointer: () => [x + (this.#pointer[0] * 60 - x) * ease, y + (this.#pointer[1] * 25 - y) * ease],
        scroll: () => [120 * Math.min(1, Math.max(-1, (box.top + box.height / 2) / innerHeight * 2 - 1)), 0],
      }[this.getAttribute("motion")];
      if (goal) [x, y] = goal();
    }
    const [dx, dy] = [x - this.#offset[0], y - this.#offset[1]];
    if (Math.abs(dx) + Math.abs(dy) < 0.02) return;
    this.#offset = [x, y];
    this.#turn("orbit", dx, dy);
  }

  #turn(kind, ...amounts) {
    if (!this.#engine) return;
    this.#engine[kind](...amounts);
    this.#changed = true;
    this.#wake();
  }

  #follow = (event) => {
    if (this.getAttribute("motion") !== "pointer") return;
    this.#pointer = [event.clientX / innerWidth * 2 - 1, event.clientY / innerHeight * 2 - 1];
    this.#wake();
  };

  #listen() {
    const canvas = this.#canvas;
    const full = () => this.getAttribute("controls") === "full";
    canvas.addEventListener("webglcontextlost", (event) => event.preventDefault());
    canvas.addEventListener("webglcontextrestored", () => {
      if (!this.#gl) return;
      this.#setUp();
      this.#upload();
      this.#samples = 0;
      this.#row = 0;
      this.#wake();
    });
    const pinch = () => {
      const [a, b] = [...this.#pointers.values()];
      return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, size: Math.hypot(a.x - b.x, a.y - b.y) || 1 };
    };
    canvas.addEventListener("pointerdown", (event) => {
      if (!this.hasAttribute("controls")) return;
      canvas.setPointerCapture(event.pointerId);
      this.#pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    });
    canvas.addEventListener("pointermove", (event) => {
      const last = this.#pointers.get(event.pointerId);
      if (!last) return;
      const now = { x: event.clientX, y: event.clientY };
      const height = canvas.clientHeight;
      if (this.#pointers.size === 2 && full()) {
        const before = pinch();
        this.#pointers.set(event.pointerId, now);
        const after = pinch();
        this.#turn("zoom", before.size / after.size);
        this.#turn("pan", (after.x - before.x) / height, (after.y - before.y) / height);
        return;
      }
      this.#pointers.set(event.pointerId, now);
      const [dx, dy] = [now.x - last.x, now.y - last.y];
      if (full() && (event.buttons & 2 || event.shiftKey)) this.#turn("pan", dx / height, dy / height);
      else this.#turn("orbit", dx, dy);
    });
    for (const end of ["pointerup", "pointercancel"]) {
      canvas.addEventListener(end, (event) => this.#pointers.delete(event.pointerId));
    }
    canvas.addEventListener("contextmenu", (event) => full() && event.preventDefault());
    // Only with full controls, so a scene inside a page never traps the page's scrolling.
    canvas.addEventListener("wheel", (event) => {
      if (!full()) return;
      event.preventDefault();
      if (event.deltaY) this.#turn("zoom", event.deltaY > 0 ? 1 / 0.9 : 0.9);
    }, { passive: false });
    const keys = {
      ArrowLeft: ["orbit", 20, 0], ArrowRight: ["orbit", -20, 0],
      ArrowUp: ["orbit", 0, 20], ArrowDown: ["orbit", 0, -20],
      "+": ["zoom", 0.9], "=": ["zoom", 0.9], "-": ["zoom", 1 / 0.9],
    };
    canvas.addEventListener("keydown", (event) => {
      if (!this.hasAttribute("controls") || !keys[event.key] || event.ctrlKey || event.metaKey) return;
      event.preventDefault();
      this.#turn(...keys[event.key]);
    });
  }
}

if (!customElements.get("ray-scene")) customElements.define("ray-scene", RayScene);
