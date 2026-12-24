// One worker per core. Each runs its own copy of the engine and draws its own share of the image,
// and all of them follow the same camera moves, so they stay in step.

const MAX_SAMPLES = 512; // then rest, so an open tab does not keep every core busy
const SETTLE = 120; // ms without a move before spending time on detail

let engine, view, bands;
let frame = 0; // the page numbers every change, so work for an older one can be dropped
let timer;

onmessage = async ({ data }) => {
  if (data.start) {
    ({ view, bands } = data.start);
    engine = (await WebAssembly.instantiate(data.start.module, {})).exports;
    return postMessage({ ready: true });
  }
  if (data.save) return postMessage({ saved: readText(engine.save()) });
  if (data.scene !== undefined) {
    const error = loadScene(data.scene);
    if (error) return postMessage({ error });
    postMessage({ loaded: true });
  }
  for (const [move, ...amounts] of data.moves ?? []) engine[move](...amounts);
  frame = data.frame;
  sendWhole(data.block, bands.map((band) => draw(band, data.block, 0)));
  clearTimeout(timer);
  timer = setTimeout(refine, SETTLE, frame, data.block);
};

function loadScene(text) {
  const bytes = new TextEncoder().encode(text);
  const address = engine.text(bytes.length);
  new Uint8Array(engine.memory.buffer, address, bytes.length).set(bytes);
  const errorLength = engine.load();
  return errorLength ? readText(errorLength) : "";
}

function readText(length) {
  const address = engine.text(length);
  return new TextDecoder().decode(new Uint8Array(engine.memory.buffer, address, length));
}

// Sharpens the image strip by strip, and stops as soon as something changes.
async function refine(current, shown) {
  for (const block of [4, 2]) {
    if (block >= shown) continue;
    const strips = [];
    for (const band of bands) {
      strips.push(draw(band, block, 0));
      await breathe();
      if (frame !== current) return;
    }
    sendWhole(block, strips);
  }
  for (let sample = 0; sample < MAX_SAMPLES; sample++) {
    for (const band of bands) {
      const pixels = draw(band, 1, sample);
      postMessage({ frame, band, pixels, samples: sample + 1 }, [pixels.buffer]);
      await breathe();
      if (frame !== current) return;
    }
  }
}

// Lets waiting messages in. Unlike setTimeout, this has no minimum delay.
const channel = new MessageChannel();
const breathe = () => new Promise((resolve) => {
  channel.port1.onmessage = resolve;
  channel.port2.postMessage(0);
});

function draw(band, block, sample) {
  const { width, height, rows } = view;
  const address = engine.render(width, height, band * rows, rows, block, sample);
  // Copied out, because the next call reuses this memory.
  const length = (width / block) * (rows / block) * 4;
  return new Uint8ClampedArray(engine.memory.buffer, address, length).slice();
}

function sendWhole(block, strips) {
  postMessage({ frame, block, bands, strips }, strips.map((strip) => strip.buffer));
}
