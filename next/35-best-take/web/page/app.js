const { bindSlider, bindWaveform } = Glyphwork;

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
let busy = false; // files are being read

function opened(titles) {
  [names, rate, frames] = [titles, desk.rate(), desk.frames()];
  halt();
  // The new takes get a new engine, at their own sample rate. Then the old one's memory is free again.
  if (live) letGo();
  contextRate = rate;
  place = { at: 0, frame: 0 };
  before = undefined;
  waves = titles.map((_, take) => waveOf(take));
  lanes.forEach(({ lane, name, view }, take) => {
    lane.hidden = take >= titles.length;
    name.textContent = titles[take] ?? '';
    view.mark(null);
    view.show(waves[take] ?? null);
  });
  best.show(waves[0]);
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
  return `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0')}`;
};

// A take's lowest and highest samples, as Glyphwork's view asks for them when it draws. The address first: asking for it can
// move the memory.
const waveOf = (take) => ({
  frames,
  step: rate / 2,
  peaks(from, to, columns) {
    const at = desk.view(take, columns);
    return new Float32Array(desk.memory.buffer, at, 2 * columns);
  },
});
let waves = [];

function paint() {
  if (!frames) return;
  const at = here();
  best.playhead(at);
  for (const { view } of lanes) view.playhead(at);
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

function showPlan() {
  plan = readPlan();
  // In words too, for whoever does not see the colours.
  $('plan').textContent = plan.map(([from, take], n) => `${LETTERS[take]} ${clock(from)} to ${clock(end(n))}`).join(', ');
  $('undo').disabled = !desk.can_undo();
  best.divide(plan.map(([from, take]) => ({ from, colour: COLOURS[take], wave: waves[take], name: LETTERS[take] })));
  // A take has its colour where it is heard.
  lanes.forEach(({ view }, take) => view.divide(plan.map(([from, its]) => ({ from, colour: its === take ? COLOURS[take] : undefined }))));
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

const format = (frame) => clock(frame, 0);
let before; // the plan from before the hand that pulls a cut

const best = bindWaveform($('best'), {
  seek,
  cut(piece, frame) {
    if (!before) {
      before = plan;
      desk.hold(piece);
    }
    desk.drag(frame);
    planned(true);
  },
  drop: letGoOfCut,
  cancel() {
    const was = before;
    letGoOfCut();
    if (String(was) !== String(plan)) undo();
  },
}, { label: 'What is heard. Pull a cut to move it, press to go there', format, formatCut: (frame) => clock(frame) });

function letGoOfCut() {
  if (!before) return;
  before = undefined;
  desk.let_go();
  planned();
}

// A take: what a swipe marks is heard from this one.
const lanes = [...document.querySelectorAll('[data-take]')].map((lane, take) => {
  let marked;
  const view = bindWaveform(lane.querySelector('.wave'), {
    seek,
    stretch(next) {
      marked = next;
      view.mark(next);
    },
    drop() {
      view.mark(null);
      if (!marked || busy) return;
      use(take, ...marked);
      // Standing still, it goes to just before the stretch, so that Play lets you hear how it comes in.
      if (!playing) seek(marked[0] - rate / 2);
    },
    cancel: () => view.mark(null),
  }, { label: `Take ${LETTERS[take]}. Swipe across a stretch to hear it from here`, format });
  lane.querySelector('.all').onclick = () => use(take, 0, frames);
  return { lane, view, name: lane.querySelector('.name') };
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
  if (event.type === 'keydown' && frames && !before && !event.repeat) KEYS[key]();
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

// Something to choose from at once. It is made here, by the same module.
if (desk.open_demo()) {
  opened(['wrong note in bar 2', 'wrong note in bar 3', 'wrong note in bar 4']);
  say('Press Play, and swipe across the good parts.');
} else say(`No takes: ${deskText()}.`);
