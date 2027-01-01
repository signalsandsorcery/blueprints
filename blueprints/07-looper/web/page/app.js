// ───────────────────────── the layers ─────────────────────────

const [LAYERS, STEPS, BEATS] = [4, 16, 4]; // sixteenths and beats of a bar
const [PLAY, STOP, RECORD, UNDO, REDO, CLEAR] = [0, 1, 2, 3, 4, 5]; // what can be pressed, as the engine numbers it
const [BEGINS, STEP, WAITS, LEFT, RECORDS, ROUND, THROWN, UNDONE, REDONE, CLEARED, NOTHING, REST] = Array(12).keys(); // what it reports
const FULL = 100; // the level at which a layer is as loud as it was played

const SOUNDS = ['Drums', 'Bass', 'Keys', 'Strings'];
const DRUMS = ['Kick', 'Snare', 'Closed hat', 'Open hat', 'Clap', 'Low tom', 'High tom', 'Rim'];
const NOTES = ['A', 'C', 'D', 'E', 'G', 'A', 'C', 'D'];

let voice = 1; // which one the pads play
let bars = 2; // how long the next layer will be
let beatOn = true;
let waits = false; // a recording waits for its bar
let step = -1; // the sixteenth that is heard
const rate = () => context?.sampleRate ?? 48000;
const tempoNow = () => Number($('tempo').value);

// What each layer does, as far as it is heard: 'empty', 'records', 'plays' or 'off', which Redo can bring back.
const layers = Array.from({ length: LAYERS }, (_, n) => {
  const made = document.importNode($('reel').content, true).firstElementChild;
  const [disc, title, knob, mute] = made.children;
  const [label, output, input] = knob.children;
  const layer = { n, state: 'empty', bars: 0, begins: 0, mute: false, wave: undefined, kept: false, made, hand: disc.querySelector('.hand'), says: disc.querySelector('.says'), canvas: disc.querySelector('canvas'), title, input, button: mute };
  input.id = `level${n}`;
  label.htmlFor = output.htmlFor = input.id;
  input.ariaLabel = `Layer ${n + 1}, level`;
  mute.ariaLabel = `Layer ${n + 1}, mute`;
  layer.knob = Glyphwork.bindKnob(input, output, { unit: '%', home: FULL, onInput: () => tell(mix) });
  layer.knob.show(FULL);
  mute.onclick = () => {
    layer.mute = !layer.mute;
    tell(mix);
    show();
  };
  $('reels').append(made);
  return layer;
});
const mix = () => ({ mix: layers.map(({ input, mute }) => [input.value / FULL, mute]) });
const is = (...states) => layers.filter(({ state }) => states.includes(state));
const recording = () => is('records')[0];
const there = () => is('records', 'plays').length;

function empty(layer) {
  Object.assign(layer, { state: 'empty', mute: false, wave: undefined, kept: false });
  layer.knob.show(FULL);
  stand(layer);
  draw(layer);
}

// ───────── a layer's picture: its sound around a circle, from the top, and a hand that goes round with it ─────────

function draw({ canvas, wave }) {
  const size = Math.round(canvas.clientWidth * (window.devicePixelRatio || 1));
  if (!size) return;
  canvas.width = canvas.height = size;
  const pen = canvas.getContext('2d');
  const [middle, inner, most] = [size / 2, size * 0.27, size * 0.2];
  pen.translate(middle, middle);
  pen.strokeStyle = '#ffffff1c';
  pen.lineWidth = size / 160;
  pen.beginPath();
  pen.arc(0, 0, inner, 0, 2 * Math.PI);
  pen.stroke();
  if (!wave) return;
  pen.fillStyle = getComputedStyle(canvas).color;
  const wide = (2 * Math.PI * inner * 0.7) / wave.length;
  wave.forEach((peak, n) => {
    if (peak < 0.002) return;
    const tall = most * Math.min(1, Math.sqrt(peak / 0.5));
    pen.save();
    pen.rotate((2 * Math.PI * (n + 0.5)) / wave.length);
    pen.fillRect(-wide / 2, -inner - tall, wide, tall * 1.3);
    pen.restore();
  });
}

const stand = (layer) => { layer.turning?.cancel(); layer.turning = undefined; };
// The hand goes round once in a round. It is put in its place at the beginning of each one, and when Play is pressed.
function turn(layer) {
  const long = layer.bars * STEPS;
  const at = (((step - layer.begins) % long) + long) % long;
  const duration = (layer.bars * BEATS * 60000) / tempoNow();
  stand(layer);
  layer.turning = layer.hand.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], { duration, iterations: 2 });
  layer.turning.currentTime = (duration * at) / long;
}

// ───────────────────────── what is heard ─────────────────────────

// The shared part calls this for each report of the engine, when it is heard. Without a report the sound is gone.
function light(at, report) {
  if (!report) {
    if (there()) say('The browser took the sound away, and the layers with it.');
    layers.forEach(empty);
    [waits, step] = [false, -1];
    return show();
  }
  const { what, number, wave } = report;
  const layer = layers[report.layer];
  if (wave) {
    layers[wave.of].wave = wave.columns;
    draw(layers[wave.of]);
  }
  if (what === STEP) {
    step = number;
    for (const one of is('records', 'plays')) if (!one.turning) turn(one);
    if (step % BEATS) return; // only a beat is shown
  } else if (what === WAITS) waits = true;
  else if (what === LEFT) waits = false;
  else if (what === RECORDS) {
    waits = false;
    say('');
    is('off').forEach(empty);
    Object.assign(layer, { state: 'records', bars: Math.round((number * tempoNow()) / (240 * rate())), begins: step, mute: false, wave: undefined, kept: false });
    layer.knob.show(FULL);
    turn(layer);
    draw(layer);
  } else if (what === ROUND) {
    if (layer.state === 'records') {
      layer.state = 'plays';
      if (there() === 1) say('It comes round. Press Record again to play over it.');
    }
    turn(layer);
  } else if (what === THROWN) empty(layer);
  else if (what === UNDONE) layer.state = 'off';
  else if (what === REDONE) layer.state = 'plays';
  else if (what === CLEARED) layers.forEach(empty);
  else if (what === REST) {
    [waits, step] = [false, -1];
    layers.forEach(stand);
  }
  show();
}

function show() {
  const records = recording();
  const next = there(); // the layer that a recording that waits will be
  layers.forEach((layer) => {
    const { n, state, made, says, title, button, input, mute } = layer;
    const comes = waits && n === next;
    for (const name of ['records', 'plays', 'off']) made.classList.toggle(name, state === name);
    made.classList.toggle('muted', mute);
    const beats = BEATS - Math.floor(Math.max(0, step) / BEATS) % BEATS;
    const bar = Math.floor((step - layer.begins) / STEPS) + 1;
    says.textContent = comes ? (records ? 'next' : step < 0 ? '' : `in ${beats}`) : state === 'records' ? `${bar} of ${layer.bars}` : state === 'off' ? 'off' : '';
    const long = state === 'empty' ? '' : `, ${layer.bars} ${layer.bars === 1 ? 'bar' : 'bars'}`;
    title.textContent = `Layer ${n + 1}${long}`;
    button.ariaPressed = mute;
    button.disabled = input.disabled = state !== 'plays';
  });
  const full = next === LAYERS;
  $('record').classList.toggle('waits', waits);
  $('record').classList.toggle('records', Boolean(records) && !waits);
  $('record').ariaPressed = waits || Boolean(records);
  $('record').disabled = full;
  $('recordText').textContent = waits ? 'Waits for the bar' : full ? (records ? 'Recording' : 'All four are there') : records ? 'Recording' : 'Record';
  $('undo').disabled = !waits && !next;
  $('redo').disabled = waits || !is('off').length;
  $('clear').disabled = !waits && layers.every(({ state }) => state === 'empty');
  $('save').disabled = !is('plays').length;
  $('tempo').disabled = waits || next > 0;
  $('tempo').title = next ? 'The layers fit this tempo only' : '';
  [...$('beats').children].forEach((dot, n) => dot.classList.toggle('lit', step >= 0 && n === Math.floor(step / BEATS) % BEATS));
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. A new engine has no layers.
const first = () => [{ tempo: tempoNow() }, { beat: beatOn }];
const level = () => ($('volume').value / 100) ** 2;

async function press(kind, long = 0) {
  if (kind === RECORD && !playing) {
    setPlaying(true);
    requestAnimationFrame(follow);
  }
  const mine = presses;
  try { await open(); } catch { return; } // the shared part has said why
  // Stop came before the sound had begun: then nothing is recorded.
  if (kind === RECORD && mine !== presses) return;
  send({ press: [kind, long] });
}
function pressRecord() {
  if ($('record').disabled) return;
  if (waits) press(UNDO);
  else press(RECORD, bars);
}

// ───────── the pads ─────────

const SHORTEST_TAP_MS = 120;
let taps = 0;
const held = new Map(); // what holds a pad down: a finger, by its number, or a key
function down(by, pad) {
  up(by);
  taps += 1;
  held.set(by, { voice, id: taps, pad, since: performance.now() });
  pads[pad].classList.add('hit');
  send({ tap: { down: [voice, taps, pad, 0.8] } }).catch(() => {}); // open() has said why
}
function up(by) {
  const tap = held.get(by);
  if (!tap) return;
  held.delete(by);
  // A quick finger comes down and goes up in the same moment. The note still lasts long enough to be heard.
  setTimeout(() => {
    if (![...held.values()].some(({ pad }) => pad === tap.pad)) pads[tap.pad].classList.remove('hit');
    send({ tap: { up: [tap.voice, tap.id] } }).catch(() => {});
  }, SHORTEST_TAP_MS - (performance.now() - tap.since));
}
const pads = NOTES.map((_, pad) => {
  const made = document.createElement('button');
  made.onpointerdown = (event) => {
    if (event.button) return;
    // A finger that slides off lets its pad go by being lifted, wherever that is.
    made.setPointerCapture?.(event.pointerId);
    down(event.pointerId, pad);
  };
  made.onpointerup = made.onpointercancel = made.onlostpointercapture = (event) => up(event.pointerId);
  // Enter, and a screen reader's press, have no finger.
  made.onclick = (event) => {
    if (event.detail || event.pointerId > 0) return;
    down('press', pad);
    setTimeout(() => up('press'), 200);
  };
  $('pads').append(made);
  return made;
});
function showPads() {
  pads.forEach((made, pad) => {
    const name = voice ? NOTES[pad] : DRUMS[pad];
    made.textContent = name;
    made.ariaLabel = `Pad ${pad + 1}, ${name}`;
  });
}

// ───────────────────────── a file ─────────────────────────

// The layers are on the audio thread, and nowhere else. The page asks for them a piece at a time, and gives them to an engine of
// its own, which plays one round into the file. The sound goes on meanwhile.
let desk;
let sent; // what waits for the next piece
function engineSays(message) {
  if (message.sides) sent?.(message);
}
function piece(layer, from) {
  return new Promise((done, fail) => {
    const late = setTimeout(() => fail(new Error('the browser holds the sound back')), 5000);
    sent = (message) => {
      if (String(message.of) !== String([layer, from])) return; // an answer that came too late for its question
      clearTimeout(late);
      done(message);
    };
    if (live) live.node.port.postMessage({ copy: [layer, from] });
    else fail(new Error('the browser took the sound away, and the layers with it'));
  });
}
async function copyLayer({ n }) {
  let first;
  for (let from = 0, frames = 1; from < frames;) {
    const next = await piece(n, from);
    first ??= next;
    frames = first.frames;
    // Undo and a new recording, for one, while it was copied.
    if (!next.tape || next.tape !== first.tape || !next.sides[0].length) throw new Error('the layers changed. Press Save again');
    if (!from && !desk.lay_room(frames)) throw new Error('there is no room for this layer');
    next.sides.forEach((side, n) => new Float32Array(desk.memory.buffer, desk.lay_side(n), frames).set(side, from));
    from += next.sides[0].length;
  }
  if (!desk.lay(first.bars, first.begins)) throw new Error('this layer cannot be copied');
}

const heardNow = () => is('plays').filter(({ mute, input }) => !mute && input.value > 0);
async function wavFile(bits, chosen = heardNow()) {
  if (!chosen.length) throw new Error('no layer is heard');
  desk ??= (await WebAssembly.instantiate(wasm)).instance.exports;
  const levels = chosen.map(({ input }) => input.value / FULL);
  desk.start(rate());
  desk.tempo(tempoNow());
  desk.beat(beatOn);
  for (const layer of chosen) await copyLayer(layer);
  levels.forEach((level, n) => desk.level(n, level));
  if (!desk.save(bits)) throw new Error('there is nothing to save');
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const chosen = heardNow();
  const long = Math.max(0, ...chosen.map(({ bars }) => bars));
  const name = `loop-${long}-${long === 1 ? 'bar' : 'bars'}-${tempoNow()}bpm.wav`;
  const pictures = chosen.map(({ wave }) => wave);
  const all = chosen.length === is('plays').length;
  try {
    saveFile(await wavFile(24, chosen), name);
    // What you played is safe only in a file with all of it.
    if (all) chosen.forEach((layer, n) => { if (layer.wave === pictures[n]) layer.kept = true; });
    say(all ? `Saved ${name}` : `Saved ${name} without the silent layers`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}
// A browser asks before the page is left or loaded again, but only when there is a layer that is in no file with all of them.
addEventListener('beforeunload', (event) => { if (is('records', 'plays').some(({ kept }) => !kept)) event.preventDefault(); });

// ───────────────────────── hands ─────────────────────────

function choices(host, texts, get, set) {
  const all = texts.map(([value, text]) => {
    const made = document.createElement('button');
    made.textContent = text;
    made.onclick = () => { set(value); look(); };
    host.append(made);
    return [value, made];
  });
  const look = () => all.forEach(([value, made]) => { made.ariaPressed = value === get(); });
  look();
}
choices($('sounds'), SOUNDS.map((name, n) => [n, name]), () => voice, (n) => { voice = n; showPads(); });
choices($('lengths'), [[1, '1 bar'], [2, '2 bars'], [4, '4 bars']], () => bars, (n) => { bars = n; });

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}
let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 8000);
}

$('play').onclick = toggle;
$('record').onclick = pressRecord;
$('undo').onclick = () => press(UNDO);
$('redo').onclick = () => press(REDO);
$('clear').onclick = () => press(CLEAR);
$('save').onclick = saveSound;
$('beat').onclick = () => {
  beatOn = !beatOn;
  $('beat').ariaPressed = beatOn;
  if (live) send({ beat: beatOn });
};

const padOf = ({ key }) => (key.length === 1 && key >= '1' && key <= '8' ? key - 1 : -1);
document.addEventListener('keydown', (event) => {
  if (event.altKey || event.ctrlKey || event.metaKey || event.repeat) return;
  const key = event.key.toLowerCase();
  if (padOf(event) >= 0) down(event.key, padOf(event));
  else if (key === ' ') toggle();
  else if (key === 'r') pressRecord();
  else if (key === 'u' && !$('undo').disabled) press(UNDO);
});
document.addEventListener('keyup', (event) => up(event.key));
// Space is for the whole page, so it must not press the button that has the focus as well. Enter still does.
for (const kind of ['keydown', 'keyup']) document.addEventListener(kind, (event) => { if (event.key === ' ') event.preventDefault(); });
// A key that is let go in another window is never seen here.
window.addEventListener('blur', () => [...held.keys()].forEach(up));

Glyphwork.bindSlider($('tempo'), $('tempoText'), { unit: 'bpm', home: 97, onInput: () => {
  is('off').forEach(empty); // They were played in the old tempo, and cannot come back.
  tell(() => ({ tempo: tempoNow() }));
  show();
} }).show(97);
Glyphwork.bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel }).show(80);

showPads();
showPlaying();
show();
say('Press Record. After one bar, play the pads.');
new ResizeObserver(() => layers.forEach(draw)).observe($('reels'));
