// ───────────────────────── reading files ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here to read files. So decoding never
// keeps the audio thread waiting. A file stays where it is, on the disk, and is read again when it is about to be played:
// the engine holds the file that plays and the one after it, however long the list is.
const { instance: { exports: files } } = await WebAssembly.instantiate(wasm);

const OUTLINE = 512; // frames for each point of an outline

// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));

// One file at a time goes through the module. What is about to be played goes before what is only looked at.
const waiting = [];
let reading = false;
function inTurn(job, urgent) {
  return new Promise((done, failed) => {
    waiting[urgent ? 'unshift' : 'push'](() => job().then(done, failed));
    if (!reading) work();
  });
}
async function work() {
  reading = true;
  while (waiting.length) await waiting.shift()();
  reading = false;
}

// Reads a file's header. Throws an error with a sentence for a person.
async function openFile(blob) {
  if (blob.size > 2 ** 30) throw new Error('larger than 1 GB');
  const bytes = new Uint8Array(await blob.arrayBuffer());
  // The address first: asking for it can move the memory.
  const room = files.file_room(bytes.length);
  new Uint8Array(files.memory.buffer, room, bytes.length).set(bytes);
  if (!files.open_file()) {
    throw new Error(new TextDecoder().decode(new Uint8Array(files.memory.buffer, files.text(), files.text_bytes())));
  }
  return { rate: files.file_rate(), channels: files.file_channels(), frames: files.file_frames() };
}

// Decodes the open file in pieces. `take` gets the number of frames in each. The page can draw in between.
async function decode(scan, take) {
  let since = performance.now();
  for (let count = files.decode_piece(scan); count; count = files.decode_piece(scan)) {
    take?.(count);
    if (performance.now() - since > 12) {
      await breathe();
      since = performance.now();
    }
  }
}

// What the list shows of a file.
const look = (blob) => inTurn(async () => {
  const kind = await openFile(blob);
  await decode(true);
  const outline = new Float32Array(files.memory.buffer, files.outline(), 2 * files.outline_points()).slice();
  return { ...kind, outline, loudness: files.loudness(), even: files.even_gain() };
});

// Gives a file's samples to `post`, as the messages the worklet takes.
const deliver = (item, post) => inTurn(async () => {
  const { rate, channels, frames } = await openFile(item.blob);
  post({ expect: { id: item.id, rate, channels, frames } });
  await decode(false, (count) => {
    const piece = Array.from({ length: channels }, (_, at) => new Float32Array(files.memory.buffer, files.decoded(at), count).slice());
    post({ piece }, piece.map((channel) => channel.buffer));
  });
  post({ complete: true });
}, true);

// ───────────────────────── the list ─────────────────────────

const store = {
  get(key) { try { return localStorage.getItem(`media-player.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`media-player.${key}`, value); } catch { /* a private window */ } },
};

let list = []; // { id, name, blob, demo, rate, channels, frames, outline, loudness, even }
let current; // the item whose wave is shown
let loop; // [from, to] in frames of the current file
let numbers = 0;
let even = store.get('even') === 'true';
let repeat = store.get('repeat') === 'true';

const gainOf = (item) => (even ? item.even : 1);
function after(item) {
  return list[list.indexOf(item) + 1] ?? (repeat ? list[0] : undefined);
}

async function add(blobs, demo = false) {
  const refused = [];
  for (const blob of blobs) {
    say(`Reading ${blob.name}`);
    let seen;
    try {
      seen = await look(blob);
    } catch (error) {
      refused.push(`${blob.name}: ${error.message}`);
      continue;
    }
    // The demo makes way for a person's own files.
    const mine = !demo && list.some((item) => item.demo);
    if (mine) list = [];
    const item = { id: ++numbers, name: blob.name, blob, demo, ...seen };
    list.push(item);
    if (mine || !current) select(item, 0, mine && playing);
    else prepareNext();
    showList();
  }
  say(refused.length ? `Not opened: ${refused.join('; ')}.${refused.some((r) => r.endsWith('not a WAV or AIFF file')) ? ' This player reads WAV and AIFF.' : ''}` : '');
}

function remove(item) {
  const follower = list[list.indexOf(item) + 1] ?? list[list.indexOf(item) - 1];
  list = list.filter((other) => other !== item);
  if (item === current) {
    if (follower) select(follower, 0, playing);
    else {
      if (playing) toggle();
      current = undefined;
      cued = undefined;
      loop = undefined;
      showCurrent();
    }
  } else prepareNext();
  showList();
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given files when they are wanted.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0 }; // what was heard last: { id, at, frame }, and whether it moves on
let moving = false;
let cued; // the item the engine was told to play, in `cuedIn`
let cuedIn;
let next; // what it was told comes after that
let held = new Map(); // id → { arrival, there }: files on their way to the engine or there
let wish = 0; // counts what a person asked for, so that an older wish that took longer does nothing

const engineHas = (item) => live && cuedIn === live && cued === item;

function hand(item) {
  if (!held.has(item.id)) {
    const arrival = open().then(({ node }) => deliver(item, (message, transfer = []) => node.port.postMessage(message, transfer)));
    arrival.catch((error) => {
      held.delete(item.id);
      say(`${item.name}: ${error.message}`);
    });
    const entry = { arrival, there: false };
    arrival.then(() => { entry.there = true; }, () => {});
    held.set(item.id, entry);
  }
  return held.get(item.id).arrival;
}

// Show a file from frame `at`, and play it or have it ready.
async function select(item, at, play) {
  const mine = ++wish;
  if (item !== current) loop = undefined;
  current = item;
  cued = next = undefined;
  place = { id: item.id, at };
  moving = false;
  showCurrent();
  showList();
  setPlaying(play);
  if (!play && !live) return; // It is read when somebody presses Play.
  if (play) open(); // still inside the press, which is when a browser allows sound
  else send({ play: false });
  try {
    await hand(item);
  } catch {
    if (mine === wish) setPlaying(false);
    return;
  }
  if (mine !== wish) return;
  send({ track: { id: item.id, gain: gainOf(item), at: Math.round(place.at) } });
  if (loop) send({ loop });
  [cued, cuedIn] = [item, live];
  if (play) {
    send({ play: true });
    requestAnimationFrame(follow);
  }
  prepareNext();
}

// Have the engine ready to go on with the file after this one.
async function prepareNext() {
  if (!engineHas(current)) return;
  const [mine, was] = [wish, current];
  const follower = after(current);
  next = undefined;
  if (follower) {
    try {
      await hand(follower);
    } catch {
      return;
    }
    if (mine !== wish || was !== current || follower !== after(current) || !engineHas(current)) return;
  }
  next = follower;
  send({ next: follower ? { id: follower.id, gain: gainOf(follower) } : null });
  for (const [id, { there }] of held) {
    if (there && id !== current.id && id !== follower?.id) {
      held.delete(id);
      send({ forget: id });
    }
  }
}

function press() {
  if (!current) return $('chooser').click();
  if (engineHas(current)) {
    if (!playing && here() >= current.frames) place = { ...place, at: 0 };
    return toggle();
  }
  return select(current, place.at >= current.frames ? 0 : place.at, !playing);
}

function step(by) {
  const at = list.indexOf(current);
  // Back goes to the beginning first, as every player does.
  if (by < 0 && here() > 3 * current?.rate) return seek(0);
  const item = list[at + by] ?? (repeat && list.length ? list.at(by < 0 ? -1 : 0) : undefined);
  if (item) select(item, 0, playing);
  else if (by < 0 && current) seek(0);
}

function seek(at) {
  if (!current) return;
  at = Math.round(Math.min(Math.max(at, 0), current.frames - 1));
  place = { ...place, at };
  moving = false; // The wave shows the new place at once. It moves on when the engine says that it is heard.
  if (engineHas(current)) send({ seek: at });
  paint();
}

function setLoop(stretch) {
  // The engine takes nothing shorter than a fiftieth of a second.
  if (stretch && stretch[1] - stretch[0] < current.rate / 50) return;
  drag = undefined;
  loop = stretch?.map(Math.round);
  if (engineHas(current)) send({ loop: loop ?? null });
  showLoop();
  paint();
}

// The frames of the current file that is heard now.
function here() {
  if (!current) return 0;
  if (!moving || !live) return place.at;
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  const since = Math.max(0, heard - place.frame) / live.context.sampleRate;
  return Math.min(current.frames, place.at + since * current.rate);
}

// The shared part calls this when a report of the engine is heard: from now on it is this file, from this place.
function light(playsOn, report) {
  if (!report) {
    // The browser stopped the sound and the engine is gone. What was heard last is where Play begins.
    place = { ...place, at: here() };
    moving = false;
    [cued, next, held] = [undefined, undefined, new Map()];
    return;
  }
  const item = list.find(({ id }) => id === report.id);
  if (item && item === next && report.at === 0) {
    // The engine went on by itself, with no gap.
    next = undefined;
    if (item !== current) loop = undefined;
    current = cued = item;
    showCurrent();
    showList();
    prepareNext();
  }
  if (item !== current || cued !== current) return;
  place = report;
  moving = playsOn > 0;
  if (report.ended) setPlaying(false);
  paint();
}

// ───────────────────────── showing ─────────────────────────

const clock = (seconds, digits = 0) => {
  const whole = Math.floor(seconds * 10 ** digits) / 10 ** digits;
  return `${Math.floor(whole / 60)}:${(whole % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0')}`;
};
const seconds = (frames) => frames / (current?.rate ?? 1);

// Draw an outline into a canvas of its own, in one colour.
function drawOutline({ outline }, width, height, colour, bar, gap) {
  const canvas = new OffscreenCanvas(Math.max(1, width), Math.max(1, height));
  const context = canvas.getContext('2d');
  context.fillStyle = colour;
  const most = Math.max(0.05, outline.reduce((m, x) => Math.max(m, Math.abs(x)), 0));
  const count = Math.floor(width / (bar + gap));
  const points = outline.length / 2;
  for (let n = 0; n < count; n++) {
    const from = Math.floor((n * points) / count);
    const to = Math.max(from + 1, Math.floor(((n + 1) * points) / count));
    let [low, high] = [0, 0];
    for (let i = from; i < Math.min(to, points); i++) {
      low = Math.min(low, outline[2 * i]);
      high = Math.max(high, outline[2 * i + 1]);
    }
    const top = height / 2 - (high / most) * (height / 2 - 1);
    const bottom = height / 2 - (low / most) * (height / 2 - 1);
    context.beginPath();
    context.roundRect(n * (bar + gap), Math.min(top, height / 2 - bar / 2), bar, Math.max(bar, bottom - top), bar / 2);
    context.fill();
  }
  return canvas;
}

let drawn; // the current file's outline at the canvas's size, twice: to come and played
let pointed; // where the mouse points, 0 to 1
const canvas = $('canvas');

function paint() {
  const scale = devicePixelRatio || 1;
  const width = Math.round(canvas.clientWidth * scale);
  const height = Math.round(canvas.clientHeight * scale);
  if (canvas.width !== width || canvas.height !== height) {
    [canvas.width, canvas.height] = [width, height];
    drawn = undefined;
  }
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  if (current) {
    if (drawn?.item !== current) {
      const [bar, gap] = [Math.round(2 * scale), Math.max(1, Math.round(scale))];
      drawn = { item: current, ahead: drawOutline(current, width, height, '#5d6875', bar, gap), played: drawOutline(current, width, height, '#ffb765', bar, gap) };
    }
    const at = here();
    const x = Math.round((at / current.frames) * width);
    if (loop) {
      const [from, to] = loop.map((frame) => (frame / current.frames) * width);
      context.fillStyle = '#8db4ee2e';
      context.fillRect(from, 0, to - from, height);
      context.fillStyle = '#8db4ee';
      for (const edge of [from, to - 2 * scale]) context.fillRect(edge, 0, 2 * scale, height);
    }
    if (x > 0) context.drawImage(drawn.played, 0, 0, x, height, 0, 0, x, height);
    if (x < width) context.drawImage(drawn.ahead, x, 0, width - x, height, x, 0, width - x, height);
    context.fillStyle = '#fff';
    context.fillRect(Math.min(x, width - 2 * scale), 0, Math.max(1, Math.round(1.5 * scale)), height);
    if (pointed !== undefined) {
      context.fillStyle = '#ffffff55';
      context.fillRect(pointed * width, 0, 1, height);
    }
    showTime(at);
  } else showTime(0);
}

let told;
function showTime(at) {
  const now = clock(seconds(at), 1);
  if ($('time').textContent !== now) $('time').textContent = now;
  // For a screen reader once a second is enough.
  const whole = Math.floor(seconds(at));
  if (told !== whole) {
    told = whole;
    $('wave').ariaValueNow = whole;
    $('wave').ariaValueText = clock(whole);
  }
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

function showCurrent() {
  drawn = told = undefined;
  drag = undefined; // A stretch that is being marked is one of the file before.
  $('name').textContent = current?.name ?? 'No file is open';
  $('length').textContent = current ? `of ${clock(seconds(current.frames))}` : '';
  $('kind').textContent = current
    ? `${current.rate / 1000} kHz, ${current.channels === 2 ? 'stereo' : 'mono'}, ${Number.isFinite(current.loudness) ? `${current.loudness.toFixed(1).replace('-', '−')} LUFS` : 'silent'}`
    : 'Open some WAV or AIFF files, or drop them here';
  $('wave').ariaValueMax = Math.floor(seconds(current?.frames ?? 0));
  showLoop();
  paint();
}

function showLoop() {
  $('stretch').textContent = loop ? `Loop ${loop.map((frame) => clock(seconds(frame), 1)).join(' to ')}` : '';
  $('loopOff').disabled = !loop;
}

function button(className, label, onclick, ...children) {
  const made = document.createElement('button');
  Object.assign(made, { className, onclick });
  if (label) made.ariaLabel = label;
  made.append(...children);
  return made;
}

function span(className, textContent) {
  return Object.assign(document.createElement('span'), { className, textContent });
}

function showList() {
  $('list').replaceChildren(...list.map((item, at) => {
    const row = document.createElement('li');
    item.small ??= Object.assign(document.createElement('canvas'), { width: 240, height: 48, ariaHidden: true });
    if (!item.small.drawn) {
      item.small.getContext('2d').drawImage(drawOutline(item, 240, 48, '#7b8794', 2, 2), 0, 0);
      item.small.drawn = true;
    }
    const face = button('file', '', () => select(item, 0, true), span('number', at + 1), span('name', item.name), item.small, span('long', clock(item.frames / item.rate)));
    if (item === current) face.ariaCurrent = 'true';
    row.append(face, button('remove', `Remove ${item.name}`, () => remove(item), '×'));
    return row;
  }));
  $('back').disabled = $('forward').disabled = !list.length;
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Pause' : 'Play';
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
  $('even').ariaPressed = even;
  $('repeat').ariaPressed = repeat;
}

// ───────────────────────── hands ─────────────────────────

// On the wave a press goes to a place. A drag marks a stretch to repeat, or moves an edge of the one there is.
let drag;
const share = (event) => {
  const box = canvas.getBoundingClientRect();
  return Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
};
const edgeAt = (event) => loop?.findIndex((frame) => {
  const { width } = canvas.getBoundingClientRect();
  return Math.abs(frame / current.frames - share(event)) * width < 8;
}) ?? -1;

$('wave').onpointerdown = (event) => {
  if (!current || event.button) return;
  const edge = edgeAt(event);
  // The other edge stays where it is.
  drag = { x: event.clientX, from: edge < 0 ? share(event) : loop[1 - edge] / current.frames, moved: false, edge, before: loop };
  $('wave').setPointerCapture(event.pointerId);
};
$('wave').onpointermove = (event) => {
  pointed = event.pointerType === 'mouse' ? share(event) : undefined;
  $('wave').style.cursor = current && edgeAt(event) >= 0 ? 'ew-resize' : '';
  if (drag && (drag.moved || Math.abs(event.clientX - drag.x) > 6)) {
    drag.moved = true;
    loop = [drag.from, share(event)].sort((a, b) => a - b).map((part) => Math.round(part * current.frames));
    showLoop();
  }
  paint();
};
$('wave').onpointerup = (event) => {
  if (!drag) return;
  const { moved, before } = drag;
  drag = undefined;
  if (!moved) return seek(share(event) * current.frames);
  const [from, to] = loop;
  if (to - from < current.rate / 50) { loop = before; showLoop(); return paint(); }
  setLoop(loop);
  // A stretch marked somewhere else is meant to be heard now.
  if (here() < from || here() >= to) seek(from);
};
$('wave').onpointercancel = () => {
  if (drag) loop = drag.before;
  drag = undefined;
  showLoop();
  paint();
};
$('wave').onpointerleave = () => { pointed = undefined; paint(); };

function loopEdge(at) {
  if (!current) return;
  const now = here();
  const [from, to] = loop ?? [0, current.frames];
  setLoop(at ? [from < now ? from : 0, now] : [now, to > now ? to : current.frames]);
}

const KEYS = {
  ' ': press,
  ArrowLeft: () => seek(here() - 5 * current?.rate),
  ArrowRight: () => seek(here() + 5 * current?.rate),
  ArrowUp: () => step(-1),
  ArrowDown: () => step(1),
  '[': () => loopEdge(0),
  ']': () => loopEdge(1),
  Escape: () => setLoop(undefined),
};

function typed(event) {
  const slider = event.target.matches('input') && event.key !== ' ';
  if (event.ctrlKey || event.metaKey || event.altKey || slider || !Object.hasOwn(KEYS, event.key)) return;
  // Everywhere on the page, so Space must not press the button that has the focus as well. Enter still does.
  event.preventDefault();
  if (event.type === 'keydown' && !(event.repeat && event.key === ' ')) KEYS[event.key]();
}

$('play').onclick = press;
$('back').onclick = () => step(-1);
$('forward').onclick = () => step(1);
$('loopFrom').onclick = () => loopEdge(0);
$('loopTo').onclick = () => loopEdge(1);
$('loopOff').onclick = () => setLoop(undefined);
$('volume').value = store.get('volume') ?? 80;
$('volume').oninput = () => {
  showVolume();
  store.set('volume', $('volume').value);
  setLevel();
};
$('even').onclick = () => {
  even = !even;
  store.set('even', even);
  showSwitches();
  if (engineHas(current)) send({ gain: gainOf(current) });
  prepareNext();
};
$('repeat').onclick = () => {
  repeat = !repeat;
  store.set('repeat', repeat);
  showSwitches();
  prepareNext();
};
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  add([...$('chooser').files]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  add([...event.dataTransfer.files]);
});
new ResizeObserver(paint).observe(canvas);

showVolume();
showSwitches();
showCurrent();
showList();

// Something to press Play on at once. The files are made here, by the same module.
const DEMO = ['Harbour lights, part 1.wav', 'Harbour lights, part 2.wav', 'Slow rain, 44.1 kHz.wav'];
const demo = inTurn(async () => DEMO.map((name, at) => {
  const size = files.demo_file(at);
  return new File([new Uint8Array(files.memory.buffer, files.file_bytes(), size).slice()], name);
})).then((made) => add(made, true));
