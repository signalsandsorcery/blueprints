// ───────────────────────── the open file ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, where it holds the open file and does
// every edit. The audio thread gets the file's samples once. After that an edit is a short list of numbers.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const COMMANDS = ['Copy', 'Cut', 'Paste', 'Delete', 'Trim', 'Fade in', 'Fade out', 'Gain', 'Normalize', 'Reverse'];
const [COPY, CUT, PASTE, DELETE] = [0, 1, 2, 3];

// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const store = {
  get(key) { try { return localStorage.getItem(`wave-editor.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`wave-editor.${key}`, value); } catch { /* a private window */ } },
};

let name = '';
let frames = 0; // the length now
let rate = 48000;
let savedAt = 0; // how many edits were done when it was saved last
let busy = false; // a file is being read or written
let version = 0; // counts the changes of the sound, for what is drawn

let selection = [0, 0]; // two equal frames are a place
let held = 0; // the end of the selection that stays when the other moves
let shown = [0, 0]; // the frames in view. They need not be whole
let looping = false;
let smooth = store.get('smooth') !== 'false';
let snapping = store.get('snap') === 'true';

// Take the file whose bytes `put` writes into the module. Returns whether it is open.
async function openBytes(title, put) {
  if (busy) return false;
  busy = true;
  say(`Reading ${title}`);
  try {
    await put();
    if (!desk.open_file()) throw new Error(deskText());
    halt();
    for (let since = performance.now(); desk.read_piece();) {
      if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
    }
  } catch (error) {
    say(`Not opened: ${title}: ${error.message}.${error.message.endsWith('not a WAV or AIFF file') ? ' This editor reads WAV and AIFF.' : ''}`);
    return false;
  } finally {
    busy = false;
  }
  [name, rate, frames, savedAt] = [title, desk.rate(), desk.frames(), 0];
  // A new file gets a new engine, at the file's own sample rate. So what is played is what is saved, and the old file's
  // memory is free again.
  if (live) letGo();
  contextRate = rate;
  desk.set_smooth(smooth);
  version += 1;
  drag = undefined;
  shown = [0, frames];
  select(0, 0);
  say('');
  return true;
}

async function openFile(file) {
  if (!file) return false;
  if (desk.edits_done() !== savedAt && !confirm(`Open ${file.name}? The edits of ${name} are not saved.`)) return false;
  return openBytes(file.name, async () => {
    if (file.size > 2 ** 30) throw new Error('larger than 1 GB');
    const bytes = new Uint8Array(await file.arrayBuffer());
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  });
}

// The whole edit as a WAV file, made in pieces.
async function wavFile(bits) {
  if (!desk.save(bits)) throw new Error('it could not be written');
  const parts = [];
  let since = performance.now();
  do {
    parts.push(new Uint8Array(desk.memory.buffer, desk.saved(), desk.saved_bytes()).slice());
    if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
  } while (desk.save_piece());
  return new Blob(parts, { type: 'audio/wav' });
}

async function save() {
  if (busy || !frames) return;
  busy = true;
  const edits = desk.edits_done();
  try {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(await wavFile(+$('bits').value));
    link.download = `${name.replace(/( edited)?\.\w+$/, '')} edited.wav`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    savedAt = edits;
    say(`Saved as ${link.download}`);
  } catch (error) {
    say(`Not saved: ${error.message}`);
  } finally {
    busy = false;
  }
}

// ───────────────────────── editing ─────────────────────────

function edit(command, value = 0) {
  if (busy) return;
  if (!desk.run(command, value, ...selection)) return say(deskText());
  if (command === COPY) say(`${length(selection)} copied`);
  else changed(COMMANDS[command]);
  showButtons();
}

function history(done, word) {
  const what = desk[`${word}_name`]() && deskText();
  if (!busy && what && done()) changed(`${what} ${word === 'undo' ? 'taken back' : 'done again'}`);
}

// The sound is another one now.
function changed(what) {
  const before = frames;
  frames = desk.frames();
  version += 1;
  drag = undefined; // It began on the sound as it was. The next press begins another.
  // What was seen whole stays whole, and nothing behind the end is shown.
  if (shown[0] <= 0 && shown[1] >= before) shown = [0, frames];
  else look(...shown);
  if (live && playing) place = { ...place, at: Math.min(here(), frames) };
  show();
  select(desk.selected(0), desk.selected(1));
  say(what);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the file when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let shownIn; // the engine that has the file
let handed = new Set(); // the sounds it has

// Give the edit to an engine: the sounds that are not among those it `has`, and the list of pieces.
function hand(post, has) {
  const pieces = desk.pieces();
  for (let n = 0; n < pieces; n++) {
    const id = desk.sound_id(n);
    if (has.has(id)) continue;
    has.add(id);
    const [channels, count, most] = [desk.sound_channels(n), desk.sound_frames(n), desk.piece_frames()];
    post({ expect: [id, rate, channels, count] });
    // This many frames at a time, because the audio thread copies them between two callbacks.
    for (let at = 0; at < count; at += most) {
      const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
        desk.memory.buffer, desk.sound_samples(n, channel) + 4 * at, Math.min(most, count - at)).slice());
      post({ piece }, piece.map((channel) => channel.buffer));
    }
    post({ complete: true });
  }
  const count = desk.pack();
  const plan = new Float64Array(desk.memory.buffer, desk.plan(), count).slice();
  post({ plan }, [plan.buffer]);
}

const post = (message, transfer = []) => live.node.port.postMessage(message, transfer);

function show() {
  if (!live) return;
  if (shownIn !== live) [shownIn, handed] = [live, new Set()];
  hand(post, handed);
}

const span = () => (selection[0] < selection[1] ? [...selection, looping] : [0, looping ? frames : 0, looping]);

async function play(at) {
  setPlaying(true);
  const mine = presses;
  await open();
  if (mine !== presses) return; // another press came while the sound was starting
  if (shownIn !== live) show();
  send({ span: span() });
  send({ play: at });
  requestAnimationFrame(follow);
}

function halt() {
  if (playing) {
    setPlaying(false);
    if (live) send({ play: false });
  }
  moving = false;
}

function press() {
  if (busy || !frames) return;
  if (playing) return halt();
  play(selection[0] < frames ? selection[0] : 0);
}

// The frame that is heard now.
function here() {
  if (!moving || !live) return place.at;
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  // At the end of a selection it turns back or stops, and the report of that comes a picture later.
  const end = place.at < selection[1] && selection[0] < selection[1] ? selection[1] : frames;
  return Math.min(end, place.at + Math.max(0, heard - place.frame));
}

// The shared part calls this when a report of the engine is heard: from now on it is this place.
function light(step, report) {
  if (!report) {
    moving = false;
    return;
  }
  place = report;
  moving = step > 0 && playing;
  if (report.ended) setPlaying(false);
  paint();
}

// ───────────────────────── selecting and looking ─────────────────────────

function select(a, b, keep = a) {
  selection = [Math.min(a, b), Math.max(a, b)].map((at) => Math.round(Math.min(Math.max(at, 0), frames)));
  held = keep;
  if (live && playing) send({ span: span() });
  showSelection();
  paint();
}

const snapped = (at) => (snapping ? desk.snap(Math.round(at)) : at);

// Show these frames: at least 16 of them, and none behind the end.
function look(from, to) {
  const wide = Math.min(Math.max(to - from, 16), frames);
  from = Math.min(Math.max(from + (to - from - wide) / 2, 0), frames - wide);
  shown = [from, from + wide];
  paint();
}

// Closer by `factor`, or wider if it is below 1, and what is at `part` of the width stays there.
function zoom(factor, part = 0.5) {
  const wide = shown[1] - shown[0];
  const next = Math.min(Math.max(wide / factor, 16), frames);
  const from = shown[0] + part * (wide - next);
  look(from, from + next);
}

function zoomToSelection() {
  const wide = selection[1] - selection[0];
  if (wide) look(selection[0] - wide * 0.05, selection[1] + wide * 0.05);
  else zoom(8, (selection[0] - shown[0]) / (shown[1] - shown[0]));
}

function zoomStep(factor) {
  // Towards the selection if it is in view.
  const middle = (selection[0] + selection[1]) / 2;
  const part = (middle - shown[0]) / (shown[1] - shown[0]);
  zoom(factor, part >= 0 && part <= 1 ? part : 0.5);
}

// ───────────────────────── showing ─────────────────────────

function clock(at, digits = 3) {
  const thousandths = Math.floor((at / rate) * 10 ** digits + 1e-6) / 10 ** digits;
  return `${Math.floor(thousandths / 60)}:${(thousandths % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0')}`;
}
const length = ([from, to]) => `${((to - from) / rate).toFixed(3)} s`;

// Draw the frames from `from` to `to` of a channel into a box, in one colour.
function drawWave(context, channel, [from, to], [left, top, width, height], colour, scale) {
  const first = Math.floor(from);
  const last = Math.min(frames, Math.ceil(to) + 1);
  const each = width / (to - from); // the width of a frame
  const middle = top + height / 2;
  const reach = height / 2 - scale;
  const y = (sample) => middle - Math.min(Math.max(sample, -1), 1) * reach;
  context.fillStyle = context.strokeStyle = colour;
  if (each > 1) {
    // Close up: every sample, joined by a line, and as a dot when there is room.
    const at = desk.view(channel, first, last, last - first);
    const samples = new Float32Array(desk.memory.buffer, at, 2 * (last - first));
    context.lineWidth = 1.2 * scale;
    context.beginPath();
    for (let n = 0; n < last - first; n++) context.lineTo(left + (first + n - from + 0.5) * each, y(samples[2 * n]));
    context.stroke();
    if (each > 5 * scale) {
      for (let n = 0; n < last - first; n++) {
        context.beginPath();
        context.arc(left + (first + n - from + 0.5) * each, y(samples[2 * n]), Math.min(each / 5, 3 * scale), 0, 7);
        context.fill();
      }
    }
    return;
  }
  const columns = Math.round(width);
  const at = desk.view(channel, Math.round(from), Math.round(to), columns);
  const points = new Float32Array(desk.memory.buffer, at, 2 * columns);
  for (let n = 0; n < columns; n++) {
    const high = y(points[2 * n + 1]);
    context.fillRect(left + n, high, 1, Math.max(scale, y(points[2 * n]) - high));
  }
}

// What does not change while it plays is drawn once, on a canvas of its own.
const layers = {};
function layer(key, made, width, height, draw) {
  if (layers[key]?.made !== made) {
    const canvas = new OffscreenCanvas(Math.max(1, width), Math.max(1, height));
    draw(canvas.getContext('2d'));
    layers[key] = { made, canvas };
  }
  return layers[key].canvas;
}

function sized(canvas) {
  const scale = devicePixelRatio || 1;
  const [width, height] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  return { context, width, height, scale };
}

// The times above the wave, as many as there is room for.
function drawRuler(context, width, scale) {
  const second = (rate * width) / (shown[1] - shown[0]); // its width
  const step = [1e-5, 1e-4, 1e-3, 1e-2, 0.1, 1, 10, 60, 600].flatMap((s) => (s < 60 ? [s, 2 * s, 5 * s] : [s, 5 * s]))
    .find((s) => s * second > 80 * scale) ?? 3600;
  const digits = Math.max(0, Math.ceil(-Math.log10(step) - 1e-9));
  context.fillStyle = '#929ba6';
  context.font = `${11 * scale}px system-ui, sans-serif`;
  for (let n = Math.ceil(shown[0] / rate / step); n * step * rate < shown[1]; n++) {
    const x = (n * step - shown[0] / rate) * second;
    context.fillRect(Math.round(x), 0, scale, 5 * scale);
    context.fillText(clock(n * step * rate, digits), x + 4 * scale, 12 * scale);
  }
}

const canvas = $('canvas');
const RULER = 18;

function paint() {
  if (!frames) {
    sized(canvas);
    sized($('overview'));
    showTime(0);
    return;
  }
  const at = playing || moving ? here() : selection[0];
  // Turn the page when the playhead leaves it.
  if (moving && !fingers.size && at >= shown[1] && shown[1] < frames) return look(at, at + shown[1] - shown[0]);
  const { context, width, height, scale } = sized(canvas);
  const channels = desk.channels();
  const x = (frame) => ((frame - shown[0]) / (shown[1] - shown[0])) * width;
  const [from, to] = selection.map(x);
  if (to > from) {
    context.fillStyle = '#8db4ee38';
    context.fillRect(from, 0, to - from, height);
  }
  const made = [version, ...shown, width, height].join();
  context.drawImage(layer('wave', made, width, height, (own) => {
    drawRuler(own, width, scale);
    const tall = (height - RULER * scale) / channels;
    for (let channel = 0; channel < channels; channel++) {
      const top = RULER * scale + channel * tall;
      own.fillStyle = '#ffffff14';
      own.fillRect(0, Math.round(top + tall / 2), width, scale);
      drawWave(own, channel, shown, [0, top, width, tall], '#aab7c6', scale);
    }
  }), 0, 0);
  context.fillStyle = '#8db4ee';
  if (to > from) for (const edge of [from, to - scale]) context.fillRect(edge, 0, scale, height);
  else context.fillRect(from - scale / 2, 0, 1.5 * scale, height);
  if (playing || moving) {
    context.fillStyle = '#ffb765';
    context.fillRect(x(at) - scale, 0, 2 * scale, height);
  }
  paintOverview(at);
  showTime(at);
}

function paintOverview(at) {
  const { context, width, height, scale } = sized($('overview'));
  const x = (frame) => (frame / frames) * width;
  context.fillStyle = '#8db4ee55';
  context.fillRect(x(selection[0]), 0, x(selection[1]) - x(selection[0]), height);
  context.drawImage(layer('overview', [version, width, height].join(), width, height, (own) => {
    drawWave(own, 0, [0, frames], [0, 0, width, height], '#66727f', scale);
  }), 0, 0);
  const [from, to] = shown.map(x);
  context.fillStyle = '#0d0f12a0';
  context.fillRect(0, 0, from, height);
  context.fillRect(to, 0, width - to, height);
  context.strokeStyle = '#aab4bf';
  context.lineWidth = scale;
  if (to - from < width - 1) context.strokeRect(from + scale / 2, scale / 2, Math.max(2, to - from - scale), height - scale);
  if (playing || moving) {
    context.fillStyle = '#ffb765';
    context.fillRect(x(at), 0, scale, height);
  }
}

function showTime(at) {
  const now = clock(at);
  if ($('time').textContent !== now) $('time').textContent = now;
}

// Every picture while something moves.
let painting = false;
function animate() {
  if (painting) return;
  painting = true;
  requestAnimationFrame(function draw() {
    paint();
    painting = playing || moving;
    if (painting) requestAnimationFrame(draw);
  });
}

function showSelection() {
  const [from, to] = selection;
  $('selection').textContent = to > from ? `${clock(from)} to ${clock(to)}, ${length(selection)}` : '';
  showButtons();
}

function showButtons() {
  const pieces = desk.pieces();
  $('name').textContent = name;
  $('length').textContent = `of ${clock(frames)}`;
  $('kind').textContent = `${rate / 1000} kHz, ${desk.channels() === 2 ? 'stereo' : 'mono'}, ${pieces === 1 ? '1 piece' : `${pieces} pieces`}`;
  const selected = selection[1] > selection[0];
  for (const made of document.querySelectorAll('[data-run]')) {
    const command = +made.dataset.run;
    // Without a selection the others change the whole file.
    made.disabled = command === PASTE ? !desk.has_copy() : !frames || (command <= 4 && !selected);
  }
  for (const word of ['undo', 'redo']) {
    const can = desk[`${word}_name`]();
    $(word).disabled = !can;
    $(word).title = can ? deskText() : '';
  }
  $('toSelection').disabled = $('save').disabled = !frames;
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
  animate();
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

function showVolume() {
  $('volume').style.setProperty('--at', `${$('volume').value}%`);
  $('volumeText').textContent = `${$('volume').value} %`;
}

function showSwitches() {
  $('loop').ariaPressed = looping;
  $('smooth').ariaPressed = smooth;
  $('snap').ariaPressed = snapping;
}

// ───────────────────────── hands ─────────────────────────

const fingers = new Map(); // what touches the wave: pointer → its place, 0 to 1
let drag; // { keep, moved, x }
let pinch; // { parts, shown } at the moment the second finger came

const share = (event, box = canvas.getBoundingClientRect()) => (event.clientX - box.left) / box.width;
const frameAt = (part) => shown[0] + Math.min(Math.max(part, 0), 1) * (shown[1] - shown[0]);
const near = (event) => {
  const { width } = canvas.getBoundingClientRect();
  if (selection[0] === selection[1]) return -1;
  return selection.findIndex((at) => Math.abs((at - shown[0]) / (shown[1] - shown[0]) - share(event)) * width < 7);
};

$('wave').onpointerdown = (event) => {
  if (event.button || !frames || busy) return;
  fingers.set(event.pointerId, share(event));
  $('wave').setPointerCapture(event.pointerId);
  if (fingers.size === 2) {
    if (drag) select(...drag.before);
    drag = undefined;
    pinch = { parts: [...fingers.values()], shown };
  } else if (fingers.size === 1) {
    const edge = near(event);
    // Shift moves the nearer end; an edge that is taken hold of moves too, and the other one stays.
    const keep = edge >= 0 ? selection[1 - edge] : event.shiftKey ? held : frameAt(share(event));
    drag = { keep, moved: event.shiftKey, x: event.clientX, before: selection };
    if (event.shiftKey) select(keep, frameAt(share(event)), keep);
  }
};
$('wave').onpointermove = (event) => {
  if (!fingers.has(event.pointerId)) {
    $('wave').style.cursor = frames && near(event) >= 0 ? 'ew-resize' : '';
    return;
  }
  fingers.set(event.pointerId, share(event));
  if (pinch && fingers.size === 2) {
    const [a, b] = pinch.parts;
    const [c, d] = [...fingers.values()];
    const wide = pinch.shown[1] - pinch.shown[0];
    const next = Math.min(Math.max((wide * Math.abs(b - a)) / Math.max(Math.abs(d - c), 0.01), 16), frames);
    // What was between the fingers stays between them.
    const from = pinch.shown[0] + ((a + b) / 2) * wide - ((c + d) / 2) * next;
    look(from, from + next);
  } else if (drag && (drag.moved || Math.abs(event.clientX - drag.x) > 4)) {
    drag.moved = true;
    select(drag.keep, frameAt(share(event)), drag.keep);
  }
};
$('wave').onpointerup = (event) => {
  if (!fingers.delete(event.pointerId)) return;
  if (pinch) {
    if (!fingers.size) pinch = undefined;
    return;
  }
  if (!drag) return;
  const { keep, moved } = drag;
  drag = undefined;
  if (moved) {
    const [stay, to] = [snapped(keep), snapped(frameAt(share(event)))];
    return select(stay, to, stay);
  }
  const at = snapped(frameAt(share(event)));
  select(at, at);
  if (playing) send({ play: Math.min(selection[0], frames - 1) });
};
$('wave').onpointercancel = (event) => {
  fingers.delete(event.pointerId);
  if (drag) select(...drag.before);
  drag = undefined;
  if (!fingers.size) pinch = undefined;
};
$('wave').ondblclick = () => select(0, frames);
$('wave').addEventListener('wheel', (event) => {
  if (!frames) return;
  event.preventDefault();
  const unit = event.deltaMode ? 20 : 1;
  if (Math.abs(event.deltaX) > Math.abs(event.deltaY) || event.shiftKey) {
    const by = ((event.deltaX || event.deltaY) * unit * (shown[1] - shown[0])) / canvas.clientWidth;
    look(shown[0] + by, shown[1] + by);
  } else zoom(Math.exp(-event.deltaY * unit * (event.ctrlKey ? 0.01 : 0.004)), share(event));
}, { passive: false });

// On the overview a press moves what is in view.
function pan(event) {
  const middle = share(event, $('overview').getBoundingClientRect()) * frames;
  const half = (shown[1] - shown[0]) / 2;
  look(middle - half, middle + half);
}
$('overview').onpointerdown = (event) => { $('overview').setPointerCapture(event.pointerId); pan(event); };
$('overview').onpointermove = (event) => { if (event.buttons) pan(event); };

// Move the place, or with Shift the free end of the selection, and keep it in view.
function go(to, extend) {
  const free = held === selection[0] ? selection[1] : selection[0];
  const from = extend ? free : selection[to < 0 ? 0 : 1];
  const at = Math.min(Math.max(Number.isFinite(to) ? from + to : to < 0 ? 0 : frames, 0), frames);
  if (extend) select(held, at, held);
  else select(at, at);
  if (at < shown[0] || at > shown[1]) {
    const wide = shown[1] - shown[0];
    look(at - wide / 2, at + wide / 2);
  }
}
const nudge = () => Math.max(1, Math.round((shown[1] - shown[0]) / 200));

const KEYS = {
  ' ': press,
  ArrowLeft: ({ shiftKey }) => go(-nudge(), shiftKey),
  ArrowRight: ({ shiftKey }) => go(nudge(), shiftKey),
  Home: ({ shiftKey }) => go(-Infinity, shiftKey),
  End: ({ shiftKey }) => go(Infinity, shiftKey),
  Delete: () => edit(DELETE),
  Backspace: () => edit(DELETE),
  Escape: () => select(selection[0], selection[0]),
  '+': () => zoomStep(2),
  '=': () => zoomStep(2),
  '-': () => zoomStep(0.5),
  l: () => $('loop').click(),
};
const undo = () => history(desk.undo, 'undo');
const redo = () => history(desk.redo, 'redo');
const COMMAND_KEYS = {
  a: () => select(0, frames),
  c: () => edit(COPY),
  x: () => edit(CUT),
  v: () => edit(PASTE),
  z: ({ shiftKey }) => (shiftKey ? redo() : undo()),
  y: redo,
  s: save,
};

function typed(event) {
  const control = event.ctrlKey || event.metaKey;
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  const keys = control ? COMMAND_KEYS : KEYS;
  // A field keeps its own keys, except Space, which means nothing in a number.
  if (event.altKey || !Object.hasOwn(keys, key) || (event.target.matches('input, select') && key !== ' ')) return;
  // Everywhere on the page, so Space must not press the button that has the focus as well. Enter still does.
  event.preventDefault();
  if (event.type === 'keydown' && !(event.repeat && key === ' ')) keys[key](event);
}

$('play').onclick = press;
$('undo').onclick = undo;
$('redo').onclick = redo;
$('save').onclick = save;
for (const made of document.querySelectorAll('[data-run]')) {
  made.onclick = () => {
    const decibels = Math.min(Math.max($('decibels').valueAsNumber || 0, -60), 24);
    edit(+made.dataset.run, decibels);
  };
}
$('loop').onclick = () => {
  looping = !looping;
  showSwitches();
  if (live && playing) send({ span: span() });
};
$('closer').onclick = () => zoomStep(2);
$('wider').onclick = () => zoomStep(0.5);
$('toSelection').onclick = zoomToSelection;
$('toAll').onclick = () => look(0, frames);
$('smooth').onclick = () => {
  smooth = !smooth;
  store.set('smooth', smooth);
  desk.set_smooth(smooth);
  version += 1;
  showSwitches();
  show();
  paint();
};
$('snap').onclick = () => {
  snapping = !snapping;
  store.set('snap', snapping);
  showSwitches();
  if (snapping) select(...selection.map(snapped));
};
$('volume').value = store.get('volume') ?? 80;
$('volume').oninput = () => {
  showVolume();
  store.set('volume', $('volume').value);
  setLevel();
};
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('beforeunload', (event) => { if (desk.edits_done() !== savedAt) event.preventDefault(); });
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFile(event.dataTransfer.files[0]);
});
new ResizeObserver(paint).observe(canvas);

showVolume();
showSwitches();
// Something to edit at once. It is made here, by the same module.
const demo = openBytes('Guitar, take 3.wav', async () => desk.demo_file())
  .then(() => say('Something fell over at 0:06.7. Drag across it and press Delete.'));
