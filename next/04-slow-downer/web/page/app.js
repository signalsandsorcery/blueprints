// ───────────────────────── the song ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to read files and look at them.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const breathe = () => new Promise((done) => setTimeout(done));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const MOST_BYTES = 2 ** 30; // as the terminal version: 20 minutes of stereo at 96 kHz as floats fit

let name = '';
let frames = 0;
let rate = 48000;
let busy = false; // a file is being read
let version = 0; // counts the songs, for what is drawn

let part = [0, 0]; // what repeats. Two equal frames are none
let close = false; // whether only the part is shown
let speed = 70; // in percent
let pitch = 0; // in semitones
let training = false; // faster after each round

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
    say(`Not opened: ${title}: ${error.message}.`);
    return false;
  } finally {
    busy = false;
  }
  [name, rate, frames] = [title, desk.rate(), desk.frames()];
  // A new song gets a new engine, at the song's own sample rate. Then the old one's memory is free again.
  if (live) letGo();
  contextRate = rate;
  version += 1;
  place = { at: 0, frame: 0, speed: speed / 100, round: 0 };
  close = false;
  choose(0, 0);
  say('');
  return true;
}

async function openFile(file) {
  if (!file) return false;
  return openBytes(file.name, async () => {
    const bytes = await fileBytes(file, MOST_BYTES);
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  });
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the song when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0, speed: 0.7, round: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let given; // the sound that has the song

const settings = () => ({
  speed: speed / 100,
  pitch,
  training: training ? [+$('step').value / 100, +$('goal').value / 100] : [0, 1],
  part,
});

function hand({ node: { port } }) {
  const [channels, most] = [desk.channels(), desk.piece_frames()];
  port.postMessage({ expect: [channels, frames] });
  // This many frames at a time, because the audio thread copies them between two callbacks.
  for (let at = 0; at < frames; at += most) {
    const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
      desk.memory.buffer, desk.sound_samples(channel) + 4 * at, Math.min(most, frames - at)).slice());
    port.postMessage({ piece }, piece.map((channel) => channel.buffer));
  }
  port.postMessage({ complete: true });
}

async function press() {
  if (busy || !frames) return;
  if (playing) return halt();
  setPlaying(true);
  const mine = presses;
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return; // The shared part has said why.
  }
  // Another press came while the sound began. The last one speaks to the engine.
  if (mine !== presses || live !== running) return;
  if (given !== running) {
    hand(running);
    given = running;
    send({ ...settings(), seek: Math.round(place.at) });
  }
  send({ play: true });
  requestAnimationFrame(follow);
}

function halt() {
  if (!playing) return;
  place = { ...place, at: here() };
  setPlaying(false);
  // Not by send(), which waits a moment: when another song is opened, the sound is let go of right after this.
  live?.node.port.postMessage({ play: false });
}

// The frame of the song that is heard now.
function here() {
  if (!moving || !live || !readings.length) return place.at;
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  // At the end of the part it turns back, and the report of that comes a picture later.
  const end = part[0] < part[1] && place.at < part[1] ? part[1] : frames;
  return Math.min(end, place.at + Math.max(0, heard - place.frame) * place.speed);
}

// The shared part calls this when a report of the engine is heard: from now on it is this place, at this speed.
function light(step, report) {
  if (!report) {
    moving = false;
    return;
  }
  place = report;
  moving = step > 0;
  if (report.ended) setPlaying(false);
  // The engine makes it faster by itself. The dial shows what is heard.
  if (training && moving && !dialling) showSpeed(Math.round(report.speed * 100));
  showRound();
  animate();
}

// Give a change to an engine that has the song. One that starts gets all of them at once.
const change = (message) => { if (live && given === live) send(message); };
// While a knob turns, one message for each picture is enough.
const turned = () => { if (live && given === live) tell(() => ({ speed: speed / 100, pitch })); };

function setSpeed(percent) {
  showSpeed(Math.min(Math.max(Math.round(percent), 50), 100));
  turned();
}

function setPitch(semitones) {
  pitch = semitones;
  turned();
}

function choose(a, b) {
  part = [Math.min(a, b), Math.max(a, b)].map((at) => Math.round(Math.min(Math.max(at, 0), frames)));
  // Shorter than a fiftieth of a second is no part.
  if (part[1] - part[0] < rate / 50) part = [0, 0];
  if (part[0] === part[1]) close = false;
  change({ part });
  showPart();
}

function seek(at) {
  at = Math.round(Math.min(Math.max(at, 0), frames - 1));
  if (part[0] < part[1] && (at < part[0] || at >= part[1])) at = part[0];
  if (live && given === live) send({ seek: at });
  if (!playing) place = { ...place, at };
  paint();
}

// ───────────────────────── showing ─────────────────────────

const clock = (at, digits = 1) => {
  const seconds = Math.floor((at / rate) * 10 ** digits + 1e-6) / 10 ** digits;
  return `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0')}`;
};

// The frames in view: the song, or the part with a little on both sides.
function shown() {
  if (!close) return [0, frames];
  const room = (part[1] - part[0]) * 0.15;
  return [Math.max(0, part[0] - room), Math.min(frames, part[1] + room)];
}

function sized(canvas) {
  const scale = devicePixelRatio || 1;
  const [width, height] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  return { context, width, height, scale };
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

function drawWave(context, [from, to], width, height, colour, scale) {
  const points = new Float32Array(desk.memory.buffer, desk.view(Math.round(from), Math.round(to), width), 2 * width);
  const y = (sample) => height / 2 - Math.min(Math.max(sample, -1), 1) * (height / 2 - scale);
  context.fillStyle = colour;
  for (let n = 0; n < width; n++) {
    const high = y(points[2 * n + 1]);
    context.fillRect(n, high, 1, Math.max(scale, y(points[2 * n]) - high));
  }
}

const canvas = $('canvas');

function paint() {
  const { context, width, height, scale } = sized(canvas);
  if (!frames || !width) return;
  const at = here();
  const view = shown();
  const x = (frame) => ((frame - view[0]) / (view[1] - view[0])) * width;
  const [from, to] = part.map(x);
  if (to > from) {
    context.fillStyle = '#8db4ee38';
    context.fillRect(from, 0, to - from, height);
  }
  context.drawImage(layer('wave', [version, ...view, width, height].join(), width, height,
    (own) => drawWave(own, view, width, height, '#aab7c6', scale)), 0, 0);
  if (to > from) {
    context.fillStyle = '#8db4ee';
    // Handles that a thumb can find.
    for (const [edge, inwards] of [[from, 1], [to, -1]]) {
      context.fillRect(edge - scale, 0, 2 * scale, height);
      context.beginPath();
      context.roundRect(inwards > 0 ? edge : edge - 12 * scale, height / 2 - 20 * scale, 12 * scale, 40 * scale, 3 * scale);
      context.fill();
    }
  }
  context.fillStyle = '#ffb765';
  context.fillRect(x(at) - scale, 0, 2 * scale, height);
  paintOverview(at, view);
  const now = clock(at);
  if ($('time').textContent !== now) $('time').textContent = now;
}

function paintOverview(at, view) {
  if (!close) return;
  const { context, width, height, scale } = sized($('overview'));
  const x = (frame) => (frame / frames) * width;
  context.drawImage(layer('overview', [version, width, height].join(), width, height,
    (own) => drawWave(own, [0, frames], width, height, '#66727f', scale)), 0, 0);
  context.strokeStyle = '#8db4ee';
  context.lineWidth = scale;
  context.strokeRect(x(view[0]), scale / 2, Math.max(3 * scale, x(view[1]) - x(view[0])), height - scale);
  context.fillStyle = '#ffb765';
  context.fillRect(x(at), 0, scale, height);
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

function showSpeed(percent) {
  speed = percent;
  dial.show(percent);
  for (const made of document.querySelectorAll('[data-speed]')) made.ariaPressed = +made.dataset.speed === percent;
}

function showPart() {
  const some = part[1] > part[0];
  $('name').textContent = name;
  $('length').textContent = `of ${clock(frames, 0)}`;
  $('part').textContent = some ? `${clock(part[0])} to ${clock(part[1])} repeats` : 'The whole song. Drag across a part to repeat it';
  $('whole').disabled = $('closer').disabled = !some;
  $('closer').ariaPressed = close;
  $('overview').hidden = !close;
  showRound();
  animate();
}

function showRound() {
  $('round').textContent = part[1] > part[0] && playing ? `Round ${place.round + 1}` : '';
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Pause' : 'Play';
  showRound();
  animate();
}

function showTraining() {
  $('training').ariaPressed = training;
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

let drag; // { keep, x, before, moved }
const frameAt = (event) => {
  const box = canvas.getBoundingClientRect();
  const [from, to] = drag?.view ?? shown();
  return from + Math.min(Math.max((event.clientX - box.left) / box.width, 0), 1) * (to - from);
};
// The end of the part that is near enough to take hold of. A thumb needs more room than a mouse.
function near(event) {
  if (part[0] === part[1]) return -1;
  const [from, to] = shown();
  const each = canvas.clientWidth / (to - from);
  const reach = event.pointerType === 'mouse' ? 9 : 24;
  const away = part.map((at) => Math.abs(at - frameAt(event)) * each);
  const nearer = away[0] < away[1] ? 0 : 1;
  return away[nearer] < reach ? nearer : -1;
}

$('wave').onpointerdown = (event) => {
  if (event.button || !frames || busy || drag) return;
  $('wave').setPointerCapture(event.pointerId);
  const end = near(event);
  drag = { id: event.pointerId, keep: end >= 0 ? part[1 - end] : frameAt(event), x: event.clientX, before: part, end, view: shown() };
};
$('wave').onpointermove = (event) => {
  if (!drag) {
    $('wave').style.cursor = frames && near(event) >= 0 ? 'ew-resize' : '';
    return;
  }
  if (event.pointerId !== drag.id || (!drag.moved && Math.abs(event.clientX - drag.x) < 6)) return;
  drag.moved = true;
  part = [drag.keep, frameAt(event)].sort((a, b) => a - b).map(Math.round);
  paint();
};
$('wave').onpointerup = (event) => {
  if (!drag || event.pointerId !== drag.id) return;
  const { keep, moved, end } = drag;
  const at = frameAt(event);
  drag = undefined;
  if (moved) {
    choose(keep, at);
    // What was chosen is heard at once.
    if (end < 0 && part[0] < part[1]) seek(part[0]);
  } else seek(at);
};
$('wave').onpointercancel = () => {
  if (drag) part = drag.before;
  drag = undefined;
  paint();
};

let dialling = false; // whether the speed is being moved by hand
// The song's own speed and pitch are where a double press goes back to.
const dial = Glyphwork.bindKnob($('speed'), $('speedText'), {
  unit: '%', home: 100, onInput: (value) => { dialling = true; setSpeed(value); }, onEnd: () => { dialling = false; },
});
const signed = (value) => (value ? `${value > 0 ? '+' : '−'}${Math.abs(value)}` : '0');
Glyphwork.bindKnob($('pitch'), $('pitchText'), { unit: 'semitones', home: 0, format: signed, onInput: setPitch });
for (const made of document.querySelectorAll('[data-speed]')) made.onclick = () => setSpeed(+made.dataset.speed);

const beginHere = () => choose(here(), part[1] > here() ? part[1] : frames);
const endHere = () => choose(part[0] < here() ? part[0] : 0, here());
$('from').onclick = beginHere;
$('to').onclick = endHere;
$('whole').onclick = () => choose(0, 0);
$('closer').onclick = () => { close = !close; showPart(); };
function train() {
  change({ training: settings().training });
  showTraining();
}
$('training').onclick = () => {
  training = !training;
  if (training && part[0] === part[1]) say('Choose a part first: it gets faster each time the part begins again.');
  train();
};
$('step').onchange = $('goal').onchange = train;

const KEYS = {
  ' ': press,
  ArrowUp: () => setSpeed(speed + 5),
  ArrowDown: () => setSpeed(speed - 5),
  ArrowLeft: () => seek(here() - 2 * rate),
  ArrowRight: () => seek(here() + 2 * rate),
  '[': beginHere,
  ']': endHere,
  Escape: () => choose(0, 0),
};
function typed(event) {
  if (event.altKey || event.ctrlKey || event.metaKey || !Object.hasOwn(KEYS, event.key)) return;
  // A field keeps its own keys, except Space, which means nothing to a slider.
  if (event.target.matches('select') || (event.target.matches('input') && event.key !== ' ')) return;
  event.preventDefault();
  if (event.type === 'keydown' && frames && !(event.repeat && event.key === ' ')) KEYS[event.key]();
}

$('play').onclick = press;
Glyphwork.bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel }).show(80);
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFile(event.dataTransfer.files[0]);
});
new ResizeObserver(paint).observe(canvas);

showSpeed(speed);
showTraining();
// Something to practise at once. It is made here, by the same module.
const demo = openBytes('Demo solo.wav', async () => desk.demo_file())
  .then(() => say('Press Play. Drag across a few notes, and they repeat.'));
