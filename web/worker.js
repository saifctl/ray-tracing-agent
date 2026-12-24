// One worker per core. Each runs its own copy of the engine and draws its own share of the image,
// and all of them follow the same camera moves, so they stay in step.

const MAX_SAMPLES = 512; // then rest, so an open tab does not keep every core busy
const COARSE = [8, 4, 2];

let engine, view, bands;
let step = Infinity;

const next = new MessageChannel();
next.port1.onmessage = draw;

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
  const resting = step === Infinity;
  step = 0;
  if (resting) next.port2.postMessage(0);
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

// Does one small piece of work, then lets waiting messages in, so the mouse never lags behind.
function draw() {
  const pass = Math.floor(step / bands.length);
  if (pass === 0) {
    // The coarsest pass is quick, so do it whole: the picture then moves in one piece.
    bands.forEach((band) => drawBand(band, COARSE[0], 0));
    step = bands.length;
  } else {
    const sample = Math.max(0, pass - COARSE.length);
    drawBand(bands[step % bands.length], COARSE[pass] ?? 1, sample);
    step += 1;
  }
  if (step >= bands.length * (COARSE.length + MAX_SAMPLES)) step = Infinity;
  else next.port2.postMessage(0);
}

function drawBand(band, block, sample) {
  const { width, height, rows } = view;
  const address = engine.render(width, height, band * rows, rows, block, sample);
  // Copied out, because the next call reuses this memory.
  const pixels = new Uint8ClampedArray(engine.memory.buffer, address, width * rows * 4).slice();
  postMessage({ band, pixels, samples: block === 1 ? sample + 1 : 0 }, [pixels.buffer]);
}
