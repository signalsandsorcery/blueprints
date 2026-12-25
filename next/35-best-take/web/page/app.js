// ───────────────────────── the takes ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, for the files, the plan and its Undo.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const LETTERS = 'ABC';
const COLOURS = ['#74aaf4', '#ecc65c', '#dd8bd0'];
const MOST_BYTES = 2 ** 29; // as the terminal version: five minutes of stereo at 192 kHz as floats fit

const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes())).replace(/^it: /, '');

let names = [];
let frames = 0;
let rate = 48000;
let plan = []; // which take is heard from which frame on: [from, take], one after the other
let version = 0; // counts the openings, for what is drawn
let busy = false; // files are being read

function opened(titles) {
  [names, rate, frames] = [titles, desk.rate(), desk.frames()];
  halt();
  // The new takes get a new engine, at their own sample rate. Then the old one's memory is free again.
  if (live) letGo();
  contextRate = rate;
  version += 1;
  place = { at: 0, frame: 0 };
  drag = undefined;
  lanes.forEach(({ lane, name }, n) => {
    lane.hidden = n >= titles.length;
    name.textContent = titles[n] ?? '';
  });
  showPlan();
}

async function openFiles(files) {
  if (busy || !files.length) return;
  busy = true;
  // By their names, because a browser gives them in any order.
  const all = [...files].sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }));
  let title = '';
  try {
    if (all.length > LETTERS.length) throw new Error(`${all.length} files, and there is room for three takes`);
    for (const file of all) {
      title = `${file.name}: `;
      say(`Reading ${file.name}`);
      const bytes = await fileBytes(file, MOST_BYTES);
      // The address first: asking for it can move the memory.
      const room = desk.file_room(bytes.length);
      new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
      if (!desk.read_file()) throw new Error(deskText());
    }
    title = '';
    if (!desk.open_files()) throw new Error(deskText());
    opened(all.map((file) => file.name.replace(/\.[^.]*$/, '')));
    say(all.length > 1 ? 'Press Play, and swipe across the good parts.' : 'One take is open. Open two or three at once to choose between them.');
  } catch (error) {
    say(`Not opened: ${title}${error.message}.`);
  } finally {
    busy = false;
  }
}

// ───────────────────────── the plan ─────────────────────────

const readPlan = () => Array.from({ length: desk.pieces() }, (_, n) => [desk.piece_from(n), desk.piece_take(n)]);
const end = (piece) => plan[piece + 1]?.[0] ?? frames;
const pieceAt = (frame) => Math.max(0, plan.findLastIndex(([from]) => from <= frame));

// After every change of the plan. While a finger moves a cut, the engine gets at most one plan for each picture.
function planned(moving = false) {
  showPlan();
  if (!live || given !== live) return;
  if (moving) tell(() => ({ plan }));
  else {
    sending = undefined; // An older plan that still waits must not come after this one.
    live.node.port.postMessage({ plan });
  }
}

function use(take, from, to) {
  if (take >= names.length) return;
  if (!desk.use_take(take, Math.round(from), Math.round(to))) return say(`Not changed: ${deskText()}.`);
  planned();
}

// The take whose key is pressed, from what is heard now to the next cut.
function useFromHere(take) {
  const at = here();
  use(take, at, end(pieceAt(at)));
}

function undo() {
  if (desk.undo()) planned();
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the takes when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let given; // the sound that has the takes

function hand({ node: { port } }) {
  const most = desk.piece_frames();
  port.postMessage({ expect: frames });
  // This many frames at a time, because the audio thread copies them between two callbacks.
  for (let at = 0; at < frames; at += most) {
    const piece = Array.from(LETTERS, (_, take) => new Float32Array(
      desk.memory.buffer, desk.take_samples(take) + 4 * at, Math.min(most, frames - at)).slice());
    port.postMessage({ piece }, piece.map((take) => take.buffer));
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
    send({ plan, seek: Math.round(place.at) });
  }
  send({ play: true });
  requestAnimationFrame(follow);
}

function halt() {
  if (!playing) return;
  place = { ...place, at: here() };
  setPlaying(false);
  // Not by send(), which waits a moment: when other takes are opened, the sound is let go of right after this.
  live?.node.port.postMessage({ play: false });
}

// The frame of the round that is heard now.
function here() {
  if (!moving || !live || !readings.length) return Math.max(0, place.at);
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  return Math.max(0, place.at + Math.max(0, heard - place.frame)) % frames;
}

// The shared part calls this when a report of the engine is heard: from now on it is this place.
function light(step, report) {
  moving = Boolean(report) && step > 0;
  if (report) place = report;
  animate();
}

function seek(at) {
  at = Math.round(Math.min(Math.max(at, 0), frames - 1));
  if (live && given === live) send({ seek: at });
  if (!playing) place = { ...place, at };
  animate();
}

// ───────────────────────── showing ─────────────────────────

const clock = (at, digits = 1) => {
  const seconds = Math.floor((at / rate) * 10 ** digits + 1e-6) / 10 ** digits;
  return `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(digits).padStart(3 + digits, '0')}`;
};

const best = $('best');
const lanes = [...document.querySelectorAll('[data-take]')].map((lane) => ({
  lane, canvas: lane.querySelector('canvas'), name: lane.querySelector('.name'), all: lane.querySelector('.all'),
}));

function sized(canvas) {
  const scale = devicePixelRatio || 1;
  const [width, height] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  return { context, width, height, scale };
}

// A take's wave in one colour, as large as the canvas it is for. It is drawn once, on a canvas of its own, and then only
// copied. The result's canvas is higher than the others, so it has its own.
const waves = {};
function wave({ context: { canvas: { id } }, width, height, scale }, take, colour) {
  const [key, made] = [[id, take, colour].join(), [version, width, height].join()];
  if (waves[key]?.made !== made) {
    const own = new OffscreenCanvas(Math.max(1, width), Math.max(1, height));
    const context = own.getContext('2d');
    const points = new Float32Array(desk.memory.buffer, desk.view(take, width), 2 * width);
    const y = (sample) => height / 2 - Math.min(Math.max(sample, -1), 1) * (height / 2 - scale);
    context.fillStyle = colour;
    for (let n = 0; n < width; n++) {
      const high = y(points[2 * n + 1]);
      context.fillRect(n, high, 1, Math.max(scale, y(points[2 * n]) - high));
    }
    waves[key] = { made, own };
  }
  return waves[key].own;
}

const GREY = '#59636f';

// The stretch of a take that is heard, in the take's colour, on whichever canvas.
function stretch(on, take, from, to) {
  const { context, width, height } = on;
  const [left, right] = [from, to].map((at) => Math.round((at / frames) * width));
  if (right <= left) return;
  context.fillStyle = `${COLOURS[take]}24`;
  context.fillRect(left, 0, right - left, height);
  context.drawImage(wave(on, take, COLOURS[take]), left, 0, right - left, height, left, 0, right - left, height);
}

function paint() {
  if (!frames || !best.clientWidth) return;
  const at = here();
  lanes.slice(0, names.length).forEach(({ canvas }, take) => {
    const on = sized(canvas);
    const { context, width, height, scale } = on;
    context.drawImage(wave(on, take, GREY), 0, 0);
    plan.forEach(([from, its], n) => { if (its === take) stretch(on, take, from, end(n)); });
    if (drag?.take === take && drag.moved) {
      const [from, to] = [drag.from, drag.to].sort((a, b) => a - b);
      stretch(on, take, from, to);
      context.strokeStyle = COLOURS[take];
      context.lineWidth = 2 * scale;
      context.strokeRect((from / frames) * width, scale, ((to - from) / frames) * width, height - 2 * scale);
    }
    line(on, at);
  });

  const on = sized(best);
  const { context, width, height, scale } = on;
  context.font = `600 ${13 * scale}px system-ui, sans-serif`;
  plan.forEach(([from, take], n) => {
    stretch(on, take, from, end(n));
    const [left, right] = [from, end(n)].map((edge) => (edge / frames) * width);
    context.fillStyle = COLOURS[take];
    // The letter as well as the colour, where there is room for it.
    if (right - left > 24 * scale) context.fillText(LETTERS[take], left + 7 * scale, 16 * scale);
  });
  for (const [from] of plan.slice(1)) {
    const x = (from / frames) * width;
    context.fillStyle = '#f2f4f6';
    context.fillRect(x - scale / 2, 0, scale, height);
    // Something that a thumb can find.
    context.beginPath();
    context.roundRect(x - 5 * scale, height / 2 - 13 * scale, 10 * scale, 26 * scale, 4 * scale);
    context.fill();
  }
  line(on, at);
  const now = clock(at);
  if ($('time').textContent !== now) $('time').textContent = now;
}

function line({ context, width, height, scale }, at) {
  context.fillStyle = '#ffffff';
  context.fillRect((at / frames) * width - scale, 0, 2 * scale, height);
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

function showPlan() {
  plan = readPlan();
  // In words too, for whoever does not see the colours.
  $('plan').textContent = plan.map(([from, take], n) => `${LETTERS[take]} ${clock(from)} to ${clock(end(n))}`).join(', ');
  $('undo').disabled = !desk.can_undo();
  animate();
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

// ───────────────────────── hands ─────────────────────────

let drag; // { id, x, moved } and for a swipe { take, from, to }, for a cut { cut }

// One finger at a time, on any of the four waves. `take` is undefined for the result.
function touch(canvas, take) {
  const frameAt = (event) => {
    const box = canvas.getBoundingClientRect();
    return Math.min(Math.max((event.clientX - box.left) / box.width, 0), 1) * frames;
  };
  // The cut that is near enough to take hold of. A thumb needs more room than a mouse.
  const near = (event) => {
    const away = ([from]) => (Math.abs(from - frameAt(event)) / frames) * canvas.clientWidth;
    const [nearest] = plan.slice(1).map((piece, n) => [n + 1, away(piece)]).sort((a, b) => a[1] - b[1]);
    return nearest && nearest[1] < (event.pointerType === 'mouse' ? 9 : 24) ? nearest[0] : 0;
  };
  canvas.onpointerdown = (event) => {
    if (event.button || !frames || busy || drag) return;
    canvas.setPointerCapture(event.pointerId);
    drag = { id: event.pointerId, x: event.clientX, take, from: frameAt(event), to: frameAt(event) };
    if (take === undefined) drag.cut = near(event);
  };
  canvas.onpointermove = (event) => {
    if (!drag && take === undefined) canvas.style.cursor = frames && near(event) ? 'ew-resize' : '';
    if (event.pointerId !== drag?.id || (!drag.moved && Math.abs(event.clientX - drag.x) < 6)) return;
    if (!drag.moved && drag.cut) desk.hold(drag.cut);
    drag.moved = true;
    drag.to = frameAt(event);
    if (drag.cut) {
      desk.drag(Math.round(drag.to));
      planned(true);
    } else paint();
  };
  canvas.onpointerup = (event) => {
    if (event.pointerId !== drag?.id) return;
    const { moved, from, cut } = drag;
    const to = frameAt(event);
    drag = undefined;
    if (cut && moved) {
      desk.let_go();
      planned();
    } else if (!moved || take === undefined) seek(to);
    else {
      use(take, Math.min(from, to), Math.max(from, to));
      // Standing still, it goes to just before the stretch, so that Play lets you hear how it comes in.
      if (!playing) seek(Math.min(from, to) - rate / 2);
      animate();
    }
  };
  canvas.onpointercancel = (event) => {
    if (event.pointerId !== drag?.id) return;
    const { cut, moved } = drag;
    drag = undefined;
    if (cut && moved) {
      desk.let_go();
      planned();
    }
    animate();
  };
}
touch(best);
lanes.forEach(({ canvas, all }, take) => {
  touch(canvas, take);
  all.onclick = () => use(take, 0, frames);
});

const KEYS = {
  ' ': press,
  a: () => useFromHere(0),
  b: () => useFromHere(1),
  c: () => useFromHere(2),
  z: undo,
  ArrowLeft: () => seek(here() - rate / 2),
  ArrowRight: () => seek(here() + rate / 2),
  Home: () => seek(0),
};
function typed(event) {
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  // The browser's own keys stay its own, but Undo is Undo with or without Ctrl.
  if (event.altKey || ((event.ctrlKey || event.metaKey) && key !== 'z') || !Object.hasOwn(KEYS, key)) return;
  // A slider keeps its own keys, except Space, which means nothing to it.
  if (event.target.matches('input') && key !== ' ') return;
  event.preventDefault();
  if (event.type === 'keydown' && frames && !drag && !event.repeat) KEYS[key]();
}

function wavFile() {
  const size = desk.save();
  if (!size) throw new Error(deskText());
  return new Blob([new Uint8Array(desk.memory.buffer, desk.saved(), size)], { type: 'audio/wav' });
}
$('save').onclick = () => {
  try {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(wavFile());
    link.download = 'best-take.wav';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    say(`Saved as ${link.download}`);
  } catch (error) {
    say(`Not saved: ${error.message}`);
  }
};

$('play').onclick = press;
$('undo').onclick = undo;
bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel }).show(80);
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = async () => {
  await openFiles($('chooser').files);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFiles(event.dataTransfer.files);
});
new ResizeObserver(paint).observe($('lanes'));

// Something to choose from at once. It is made here, by the same module.
if (desk.open_demo()) {
  opened(['wrong note in bar 2', 'wrong note in bar 3', 'wrong note in bar 4']);
  say('Press Play, and swipe across the good parts.');
} else say(`No takes: ${deskText()}.`);
