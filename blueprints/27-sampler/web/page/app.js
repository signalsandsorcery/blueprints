// ───────────────────────── the sound ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to read files, look at them and
// find a loop.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const store = {
  get(key) { try { return localStorage.getItem(`sampler.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`sampler.${key}`, value); } catch { /* a private window */ } },
};

// How the sound is played, in the engine's order. Places are frames of the sound, times are milliseconds.
const [ROOT, CENTS, START, END, LOOPING, LOOP_START, LOOP_END, CROSSFADE, ATTACK, RELEASE] = Array(10).keys();
let patch = new Float64Array(10);

let name = '';
let rate = 48000;
let frames = 0;
let version = 0; // counts the sounds, for what is drawn
let busy = false; // a file is being read
let looped = false; // whether this sound has been looped before

// How each sound was played when another one took its place. Its settings are there again when it comes back, a file's too.
const played = new Map();
const thisSound = () => `${name}/${rate}/${frames}`;

function takeSound(title) {
  if (frames) played.set(thisSound(), { patch, looped });
  [name, rate, frames] = [title, desk.rate(), desk.frames()];
  const numbers = new Float64Array(desk.memory.buffer, desk.numbers(), 10);
  const own = numbers.slice();
  const before = played.get(thisSound());
  if (before) numbers.set(before.patch);
  patch = numbers.slice();
  version += 1;
  looped = before?.looped ?? patch[LOOPING] > 0;
  close = false;
  if (live && given === live) hand(live);
  showSound();
  return patch.some((value, at) => value !== own[at]); // whether it comes back with settings of yours
}

// Change some of the numbers. The engine's own rules bring them to where the sound has something.
function setPatch(changes, find = false) {
  const room = desk.numbers();
  const numbers = new Float64Array(desk.memory.buffer, room, 10);
  numbers.set(patch);
  for (const [at, value] of Object.entries(changes)) if (Number.isFinite(value)) numbers[at] = value;
  if (find) desk.find_loop();
  else desk.settle();
  patch = new Float64Array(desk.memory.buffer, desk.numbers(), 10).slice();
  if (live && given === live) tell(() => ({ patch: patch.slice() }));
  showPatch();
}

async function openFile(file) {
  if (!file || busy) return;
  busy = true;
  say(`Reading ${file.name}`);
  try {
    if (file.size > 2 ** 30) throw new Error('it is larger than 1 GB');
    const bytes = new Uint8Array(await file.arrayBuffer());
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
    if (!desk.open_file()) throw new Error(deskText());
    for (let since = performance.now(); desk.read_piece();) {
      if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
    }
    say(takeSound(file.name) ? 'With the settings you left it with.' : 'Play the keys. If it is out of tune, set its own key.');
  } catch (error) {
    say(`Not opened: ${file.name}: ${error.message}.`);
  } finally {
    busy = false;
  }
}

function takeDemo(number) {
  if (busy) return;
  desk.demo_sound(number);
  say(takeSound(deskText()) ? 'With the settings you left it with.' : '');
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the sound at the first press.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let given; // the engine that has the sound

function hand({ node: { port } }) {
  const [channels, most] = [desk.channels(), desk.piece_frames()];
  port.postMessage({ expect: [rate, channels, frames] });
  // This many frames at a time, because the audio thread copies them between two callbacks.
  for (let at = 0; at < frames; at += most) {
    const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
      desk.memory.buffer, desk.sound_samples(channel) + 4 * at, Math.min(most, frames - at)).slice());
    port.postMessage({ piece }, piece.map((channel) => channel.buffer));
  }
  port.postMessage({ patch: patch.slice(), complete: true });
}

// Give an order to an engine that has the sound. Orders arrive as they were given.
async function order(message) {
  const mine = presses;
  try {
    const running = await open(); // still inside the press, which is when a browser allows sound
    if (given !== running) {
      hand(running);
      given = running;
    }
    if (message.play === undefined || mine === presses) send(message);
  } catch { /* the shared part has said why */ }
}

function press() {
  if (busy) return;
  setPlaying(!playing);
  order({ play: playing });
  if (playing) requestAnimationFrame(follow);
}

// The keys that are down, by hand and by the tune: each with the time it went down.
const byHand = new Map();
let byTune = new Map();

function down(key, velocity) {
  const late = live ? (live.context.outputLatency || live.context.baseLatency || 0) * 1000 : 0;
  byHand.set(key, { since: performance.now() + late, velocity });
  order({ tap: { down: key, velocity } });
  showKeys();
}

function up(key) {
  if (!byHand.delete(key)) return;
  order({ tap: { up: key } });
  showKeys();
}

const allUp = () => [...byHand.keys()].forEach(up);

// After a change of the loop: what is held begins again, so that the change is heard at once.
function hearAgain() {
  for (const [key, { velocity }] of byHand) down(key, velocity);
}

// The shared part calls this when a change of the tune is heard.
function light(step, report) {
  const keys = step < 0 ? [] : report?.keys ?? [];
  const now = performance.now();
  byTune = new Map(keys.map((key) => [key, byTune.get(key) ?? { since: now }]));
  showKeys();
}

// Where in the sound a key is, as the sampler counts it.
function placeOf(key, since) {
  const steps = key - patch[ROOT] + patch[CENTS] / 100;
  const gone = ((performance.now() - since) / 1000) * rate * 2 ** (steps / 12);
  if (gone < 0) return -1;
  const at = patch[START] + gone;
  if (patch[LOOPING] && at >= patch[LOOP_END]) {
    return patch[LOOP_START] + ((at - patch[LOOP_START]) % (patch[LOOP_END] - patch[LOOP_START]));
  }
  return at < patch[END] ? at : -1;
}

// ───────────────────────── the keys ─────────────────────────

const NOTES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
const noteName = (key) => `${NOTES[key % 12]}${Math.floor(key / 12) - 1}`;

// A keyboard in an element. It knows nothing of the sampler: `press(key, velocity)` and `letGo(key)` say what fingers do,
// `light(keys)` shows which keys are down, and `turn(way)` moves along if not all of them are in view. So another keyboard
// with these four can take its place.
function makeKeyboard(place, { from, to, press: pressed, letGo }) {
  const strip = document.createElement('div');
  strip.className = 'strip';
  const white = (key) => ![1, 3, 6, 8, 10].includes(key % 12);
  const all = Array.from({ length: to - from + 1 }, (_, n) => from + n);
  const whites = all.filter(white).length;
  const buttons = new Map();
  let left = 0;
  for (const key of all) {
    const button = document.createElement('button');
    button.className = white(key) ? 'white' : 'black';
    button.dataset.key = key;
    button.ariaLabel = noteName(key);
    button.tabIndex = -1;
    if (white(key)) left += 1;
    else button.style.left = `${(100 * left) / whites}%`;
    if (key % 12 === 0) button.textContent = noteName(key);
    // Screen readers press with no pointer: then it is a short note.
    button.onclick = (event) => {
      if (event.detail) return;
      pressed(key, 0.8);
      setTimeout(() => letGo(key), 600);
    };
    buttons.set(key, button);
    strip.append(button);
  }
  place.append(strip);

  // Each finger holds one key, and sliding goes from key to key.
  const fingers = new Map();
  const under = ({ clientX, clientY }) => {
    const button = document.elementFromPoint(clientX, clientY)?.closest('[data-key]');
    if (!button || !strip.contains(button)) return undefined;
    const box = button.getBoundingClientRect();
    // Harder nearer to the edge, as on a real key.
    return { key: +button.dataset.key, velocity: 0.55 + 0.45 * Math.min(1, (clientY - box.top) / box.height) };
  };
  const go = (finger, next) => {
    const was = fingers.get(finger);
    if (was === next?.key) return;
    // Two fingers can hold one key.
    if (was !== undefined) {
      fingers.delete(finger);
      if (![...fingers.values()].includes(was)) letGo(was);
    }
    if (next) {
      fingers.set(finger, next.key);
      pressed(next.key, next.velocity);
    }
  };
  place.onpointerdown = (event) => {
    if (event.button) return;
    event.preventDefault();
    place.setPointerCapture(event.pointerId);
    go(event.pointerId, under(event));
  };
  place.onpointermove = (event) => {
    if (fingers.has(event.pointerId)) go(event.pointerId, under(event) ?? { key: fingers.get(event.pointerId) });
  };
  place.onpointerup = place.onpointercancel = (event) => go(event.pointerId, undefined);

  return {
    light(keys) {
      for (const [key, button] of buttons) button.classList.toggle('down', keys.has(key));
    },
    turn(way) {
      const wide = buttons.get(from).offsetWidth + 2;
      const octave = Math.min(7, Math.max(1, Math.floor(place.clientWidth / wide)));
      place.scrollBy({ left: way * octave * wide, behavior: matchMedia('(prefers-reduced-motion)').matches ? 'instant' : 'smooth' });
    },
    show(key) {
      const { offsetLeft } = buttons.get(key);
      place.scrollLeft = offsetLeft;
    },
  };
}

let holding = false;
const keyboard = makeKeyboard($('keys'), {
  from: 48, to: 84,
  press(key, velocity) {
    if (holding && byHand.has(key)) return up(key);
    down(key, velocity);
  },
  letGo(key) { if (!holding) up(key); },
});

function showKeys() {
  keyboard.light(new Set([...byHand.keys(), ...byTune.keys()]));
  animate();
}

function setHolding(on) {
  holding = on;
  $('hold').ariaPressed = on;
  if (!on) allUp();
}

// ───────────────────────── showing ─────────────────────────

let close = false; // whether only the loop is shown

function shown() {
  if (!close || !patch[LOOPING]) return [0, frames];
  const room = (patch[LOOP_END] - patch[LOOP_START]) * 0.12;
  return [Math.max(0, patch[LOOP_START] - room), Math.min(frames, patch[LOOP_END] + room)];
}

function sized(canvas) {
  const scale = devicePixelRatio || 1;
  const [width, height] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  return { context, width, height, scale };
}

// The wave is drawn once, on a canvas of its own.
let picture = { key: '' };
function waveOf([from, to], width, height, scale) {
  const key = [version, from, to, width, height].join();
  if (picture.key !== key) {
    const made = new OffscreenCanvas(width, height);
    const own = made.getContext('2d');
    const points = new Float32Array(desk.memory.buffer, desk.view(Math.round(from), Math.round(to), width), 2 * width);
    const most = points.reduce((all, x) => Math.max(all, Math.abs(x)), 0.05);
    const y = (sample) => height / 2 - (sample / most) * (height / 2 - 8 * scale);
    own.fillStyle = '#aab7c6';
    for (let n = 0; n < width; n++) {
      const high = y(points[2 * n + 1]);
      own.fillRect(n, high, 1, Math.max(scale, y(points[2 * n]) - high));
    }
    picture = { key, made };
  }
  return picture.made;
}

const [BLUE, GREEN, LAMP] = ['#8db4ee', '#7fd1a2', '#ffb765'];
const canvas = $('canvas');

function paint() {
  const { context, width, height, scale } = sized(canvas);
  if (!frames || !width) return;
  const view = drag?.view ?? shown();
  const x = (frame) => ((frame - view[0]) / (view[1] - view[0])) * width;
  if (patch[LOOPING]) {
    context.fillStyle = `${GREEN}26`;
    context.fillRect(x(patch[LOOP_START]), 0, x(patch[LOOP_END]) - x(patch[LOOP_START]), height);
    // The two stretches that are faded into each other.
    context.fillStyle = `${GREEN}44`;
    for (const at of [patch[LOOP_START], patch[LOOP_END]]) {
      context.beginPath();
      context.moveTo(x(at - patch[CROSSFADE]), height);
      context.lineTo(x(at), 0);
      context.lineTo(x(at), height);
      context.fill();
    }
  }
  context.drawImage(waveOf(view, width, height, scale), 0, 0);
  context.fillStyle = '#101216b0';
  context.fillRect(0, 0, x(patch[START]), height);
  context.fillRect(x(patch[END]), 0, width, height);
  for (const { at, colour, top, inwards } of marks()) {
    context.fillStyle = colour;
    context.fillRect(x(at) - scale, 0, 2 * scale, height);
    context.beginPath();
    context.roundRect(inwards > 0 ? x(at) : x(at) - 14 * scale, top ? 6 * scale : height - 42 * scale, 14 * scale, 36 * scale, 3 * scale);
    context.fill();
  }
  context.fillStyle = LAMP;
  for (const [key, { since }] of [...byTune, ...byHand]) {
    const at = placeOf(key, since);
    if (at >= 0) context.fillRect(x(at) - scale, 0, 2 * scale, height);
  }
}

// Every picture while a key is down.
let painting = false;
function animate() {
  if (painting) return;
  painting = true;
  requestAnimationFrame(function draw() {
    paint();
    painting = byHand.size + byTune.size > 0;
    if (painting) requestAnimationFrame(draw);
  });
}

const samplesOf = (from, count) => new Float32Array(desk.memory.buffer, desk.sound_samples(0) + 4 * from, count);

// The wave as it goes over the join: what is heard before the end of the loop, and then its beginning.
function overTheJoin(around) {
  const [start, end, fade] = [patch[LOOP_START], patch[LOOP_END], patch[CROSSFADE]];
  const before = Math.min(around, end - start);
  const out = new Float32Array(before + Math.min(around, end - start));
  const last = samplesOf(end - before, before);
  for (let n = 0; n < before; n++) {
    const away = before - n; // frames before the join
    const mix = away <= fade ? 1 - away / fade : 0;
    out[n] = last[n] * (1 - mix) + (mix ? samplesOf(start - away, 1)[0] * mix : 0);
  }
  out.set(samplesOf(start, out.length - before), before);
  return { out, join: before };
}

function paintJoin() {
  $('join').classList.toggle('none', !patch[LOOPING]);
  if (!patch[LOOPING]) return;
  const { context, width, height, scale } = sized($('joinCanvas'));
  if (!width) return;
  const { out, join } = overTheJoin(Math.round(rate * 0.012));
  const most = out.reduce((all, x) => Math.max(all, Math.abs(x)), 0.01);
  context.strokeStyle = GREEN;
  context.lineWidth = 1.6 * scale;
  context.beginPath();
  out.forEach((sample, n) => context.lineTo((n / (out.length - 1)) * width, height / 2 - (sample / most) * (height / 2 - 5 * scale)));
  context.stroke();
  context.fillStyle = '#ffffff66';
  context.fillRect((join / (out.length - 1)) * width, 0, scale, height);
}

const inSeconds = (at, digits = 3) => (at / rate).toFixed(digits);

function showPatch() {
  const looping = patch[LOOPING] > 0;
  if (!looping) close = false;
  $('loop').ariaPressed = looping;
  $('closer').ariaPressed = close;
  for (const id of ['find', 'closer', 'loopStart', 'loopEnd', 'crossfade']) $(id).disabled = !looping;
  for (const [id, at, digits] of [['start', START, 3], ['end', END, 3], ['loopStart', LOOP_START, 4], ['loopEnd', LOOP_END, 4]]) {
    if (document.activeElement !== $(id)) $(id).value = inSeconds(patch[at], digits);
  }
  dials.crossfade.show((patch[CROSSFADE] / rate) * 1000);
  dials.attack.show(patch[ATTACK]);
  dials.release.show(patch[RELEASE]);
  dials.tune.show(patch[CENTS]);
  $('root').value = Math.round(patch[ROOT]);
  $('joinText').textContent = `The join: 12 ms before and after it${patch[CROSSFADE] ? ', faded' : ''}`;
  paintJoin();
  paint();
}

function showSound() {
  $('name').textContent = `${name}, ${inSeconds(frames, 1)} s`;
  for (const button of $('sounds').children) button.ariaPressed = button.textContent === name;
  showPatch();
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop the tune' : 'Play a tune';
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

let drag; // { id, mark, view }

// What can be taken hold of in the wave: the ends above, the loop below.
function marks() {
  const ends = [{ mark: START, colour: BLUE, top: true, inwards: 1 }, { mark: END, colour: BLUE, top: true, inwards: -1 }];
  const loop = [{ mark: LOOP_START, colour: GREEN, inwards: 1 }, { mark: LOOP_END, colour: GREEN, inwards: -1 }];
  return [...ends, ...(patch[LOOPING] ? loop : [])].map((one) => ({ ...one, at: patch[one.mark] }));
}

function pointed(event) {
  const box = canvas.getBoundingClientRect();
  const view = drag?.view ?? shown();
  const each = (view[1] - view[0]) / box.width;
  return { frame: view[0] + (event.clientX - box.left) * each, each, above: event.clientY < box.top + box.height / 2 };
}

function near(event) {
  const { frame, each, above } = pointed(event);
  const reach = event.pointerType === 'mouse' ? 10 : 24;
  const away = marks().map((one) => ({
    ...one,
    // The handle lies beside its line. Where two are close, the half of the wave decides.
    far: Math.abs(one.at + one.inwards * 5 * each - frame) / each + (Boolean(one.top) === above ? 0 : reach / 2),
  })).filter(({ far }) => far < reach).sort((a, b) => a.far - b.far);
  return away[0]?.mark;
}

$('wave').onpointerdown = (event) => {
  const mark = frames && !event.button && !drag ? near(event) : undefined;
  if (mark === undefined) return;
  $('wave').setPointerCapture(event.pointerId);
  // The view stays while the finger is down.
  drag = { id: event.pointerId, mark, view: shown(), off: patch[mark] - pointed(event).frame, before: patch.slice() };
};
$('wave').onpointermove = (event) => {
  if (!drag) $('wave').style.cursor = frames && near(event) !== undefined ? 'ew-resize' : '';
  if (event.pointerId !== drag?.id) return;
  // Always from where it began: a mark that pushed another one away gives it its place back.
  patch = drag.before.slice();
  setPatch({ [drag.mark]: Math.round(pointed(event).frame + drag.off) });
};
$('wave').onpointerup = (event) => {
  if (event.pointerId !== drag?.id) return;
  drag = undefined;
  showPatch();
  hearAgain();
};
$('wave').onpointercancel = () => {
  if (!drag) return;
  patch = drag.before;
  drag = undefined;
  setPatch({});
};

const { bindSlider } = Glyphwork;
const dial = (id, unit, home, onInput) => bindSlider($(id), $(`${id}Text`), { unit, home, onInput });
const dials = {
  crossfade: dial('crossfade', 'ms', 20, (ms) => setPatch({ [CROSSFADE]: Math.round((ms / 1000) * rate) })),
  attack: dial('attack', 'ms', 0, (ms) => setPatch({ [ATTACK]: ms })),
  release: dial('release', 'ms', 120, (ms) => setPatch({ [RELEASE]: ms })),
  tune: dial('tune', 'ct', 0, (cents) => setPatch({ [CENTS]: cents })),
};
for (const id of Object.keys(dials)) $(id).addEventListener('change', hearAgain);
for (const [id, mark] of [['start', START], ['end', END], ['loopStart', LOOP_START], ['loopEnd', LOOP_END]]) {
  $(id).onchange = () => {
    setPatch({ [mark]: Math.round($(id).valueAsNumber * rate) });
    $(id).value = inSeconds(patch[mark], id.startsWith('loop') ? 4 : 3);
    hearAgain();
  };
}
$('root').append(...Array.from({ length: 73 }, (_, n) => new Option(noteName(24 + n), 24 + n)));
$('root').onchange = () => {
  setPatch({ [ROOT]: +$('root').value });
  hearAgain();
};

function setLoop() {
  const on = !patch[LOOPING];
  // The first time it looks for a good one by itself.
  setPatch({ [LOOPING]: on ? 1 : 0 }, on && !looped);
  looped ||= on;
  hearAgain();
}

// The keys A to K and the row above them, as on a piano.
const PIANO = 'awsedftgyhujkolp';
let octave = 60;
const typing = new Map(); // which key of the piano a key of the computer holds
function typed(event) {
  const letter = event.key.toLowerCase();
  if (event.type === 'keyup') {
    if (event.key === ' ') event.preventDefault();
    if (typing.has(event.code)) up(typing.get(event.code));
    typing.delete(event.code);
    return;
  }
  if (event.altKey || event.ctrlKey || event.metaKey || event.target.matches('select, [type=number]')) return;
  if (event.key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat) press();
    return;
  }
  if (event.repeat) return;
  if (letter === 'z') octave = Math.max(24, octave - 12);
  if (letter === 'x') octave = Math.min(96, octave + 12);
  const at = PIANO.indexOf(letter);
  if (at < 0 || letter.length !== 1) return;
  const key = octave + at;
  typing.set(event.code, key);
  down(key, 0.8);
}

$('play').onclick = press;
$('loop').onclick = setLoop;
$('find').onclick = () => {
  setPatch({}, true);
  hearAgain();
};
$('closer').onclick = () => { close = !close; showPatch(); };
$('hold').onclick = () => setHolding(!holding);
$('lower').onclick = () => keyboard.turn(-1);
$('higher').onclick = () => keyboard.turn(1);
for (const button of $('sounds').children) button.onclick = () => takeDemo(+button.dataset.sound);
$('volume').value = store.get('volume') ?? 80;
bindSlider($('volume'), $('volumeText'), {
  unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); },
});
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
// A key that is let go while the page is not looked at sends nothing.
addEventListener('blur', () => { if (!holding) allUp(); typing.clear(); });
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFile(event.dataTransfer.files[0]);
});
new ResizeObserver(() => { paint(); paintJoin(); }).observe(canvas);

takeDemo(0);
keyboard.show(60);
say('Play the keys, or drop a sound of your own.');
