// ───────────────────────── the tempo line ─────────────────────────

// The engine's module is used twice: by the browser's audio thread for the sound, and here, as the desk. The desk says what tempo the
// line gives at each place, so that the page draws what is heard, and it reads a file that is dropped on the page.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;

const words = (of) => {
  const length = desk[of]();
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), length));
};
const { bars: BARS, beats: BEATS, ppq: PPQ, points: MOST, tempo: TEMPOS } = JSON.parse(words('about'));
const LENGTH = BARS * BEATS * PPQ;
const TRACE = 600; // how many tempos of the line are drawn
const MOST_BYTES = 64 * 2 ** 20; // of a file

let nextId = 1;
// The points from left to right: { id, at, value, shape }. `at` is in ticks, `value` in beats a minute, and `shape` says how the
// line goes on to the next point: 0 holds the tempo, 1 is a ramp.
const read = (numbers) => Array.from({ length: numbers.length / 3 }, (_, n) => ({ id: nextId++, at: numbers[3 * n], value: numbers[3 * n + 1], shape: numbers[3 * n + 2] }));
const numbersOf = (points) => Float64Array.from(points.flatMap(({ at, value, shape }) => [at, value, shape]));
const example = () => read([...new Float64Array(desk.memory.buffer, ...((count) => [desk.plan(), count])(desk.example()))]);
let song = example();

function taken(numbers) {
  const room = desk.plan_room(numbers.length);
  if (room) new Float64Array(desk.memory.buffer, room, numbers.length).set(numbers);
  return Boolean(room && desk.apply());
}
const applied = (points) => taken(numbersOf(points));
// Put `next` in the place of the line. If the desk refuses it, the desk has kept the line it had, and the page says why.
function change(next) {
  if (!applied(next)) {
    const why = words('refusal') || `the tempo line has from 1 to ${MOST} points`;
    say(`${why[0].toUpperCase()}${why.slice(1)}.`);
    return false;
  }
  song = next;
  show();
  keep.save();
  tell(message);
  return true;
}
const message = () => ({ plan: numbersOf(song) });
const withPoint = (id, more) => song.map((point) => (point.id === id ? { ...point, ...more } : point));

// The page's address has the line, as the row of numbers that the engine takes. The engine says whether it can be.
const written = () => numbersToText(numbersOf(song));
const keep = keepInAddress('tempo-track.line', {
  write: written,
  read(text) {
    const numbers = textToNumbers(text);
    return numbers && numbers.length % 3 === 0 && taken(numbers) ? read(numbers) : null;
  },
  onLink: (linked) => all(linked, 'Another link'),
});
const steps = keepSteps({
  now: () => song,
  go(was) {
    change(was);
    if (chosen && !pointOf(chosen)) choose(null);
  },
});
// Another line in the place of this one.
function all(line, name) {
  const was = song;
  choose(null);
  if (change(line)) steps.step(name, was);
}
if (keep.opened) {
  const own = song; // the line that the page comes with
  song = keep.opened;
  steps.step('The line from before', own);
}

// ───────────────────────── the loop ─────────────────────────

let drums = null; // a loop from a file: { rate, channels }. None: the engine plays the one it comes with
let about = {}; // the loop that is shown: { name, rate, frames, beats, tempo }
let given; // the sound whose engine has `drums`

// Show the desk's loop, and give it to the engine. `name` is the file's, or nothing for the loop it comes with.
function take(name) {
  const [rate, frames] = [desk.loop_rate(), desk.loop_frames()];
  about = { name: name ?? 'Built-in loop', rate, frames, beats: desk.loop_beats(), tempo: desk.loop_tempo() };
  if (name) {
    const channels = Array.from({ length: desk.loop_channels() }, (_, n) => new Float32Array(desk.memory.buffer, desk.loop_samples(n), frames).slice());
    drums = { rate, channels };
    // The engine plays one frame of a loop for one frame of its own. So it runs at the loop's sample rate, and a running one at
    // another rate is let go of: the next press makes a new one.
    if (live && live.context.sampleRate !== rate) letGo();
    contextRate = rate;
    given = undefined;
    if (live) hand(live);
  } else {
    drums = null;
    live?.node.port.postMessage({ own: true });
  }
  const peaks = (from, to, columns) => new Float32Array(desk.memory.buffer, desk.loop_view(from, to, columns), 2 * columns).slice();
  const top = Math.max(0.1, ...peaks(0, frames, 256).map(Math.abs));
  wave.show({ frames, peaks, top });
  showLoop(null);
}
function hand(running) {
  if (given === running) return;
  given = running;
  if (drums) running.node.port.postMessage({ loop: drums });
}

async function openFile(file) {
  if (!file) return;
  try {
    const bytes = await fileBytes(file, MOST_BYTES);
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
    if (!desk.file_read()) throw new Error(words('refusal'));
  } catch (error) {
    say(`Not opened: ${file.name}: ${error.message}.`);
    return;
  }
  take(file.name);
  say(`${file.name}: taken as ${about.beats} ${about.beats === 1 ? 'beat' : 'beats'} at ${about.tempo.toFixed(1)} bpm.`);
}

// What the loop is, and while it plays how fast it has to go to keep up.
function showLoop(tempo) {
  const { name, beats, tempo: own, rate } = about;
  const speed = tempo === null ? '' : ` Now at ${Math.round((100 * tempo) / own)} % of its speed.`;
  const told = document.createElement('b');
  told.textContent = name;
  // The built-in loop is made at whatever rate the sound runs at.
  $('about').replaceChildren(told, `: ${beats} ${beats === 1 ? 'beat' : 'beats'} at ${own.toFixed(1)} bpm of its own${drums ? `, ${rate} Hz` : ''}.${speed}`);
  $('own').disabled = !drums;
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The two levels are the engine's, so there is no volume besides.
const gainOf = (id) => ($(id).value / 80) ** 2; // 80 % is the level as it is, and 100 % is 4 dB more
const levels = () => ({ levels: [gainOf('notes'), gainOf('drums')] });
const first = () => [message(), levels()];
const level = () => 1;

async function press() {
  setPlaying(!playing);
  const mine = presses;
  if (playing) requestAnimationFrame(follow);
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return; // The shared part has said why.
  }
  // Another press came while the sound began. The last one speaks to the engine.
  if (mine !== presses || live !== running) return;
  hand(running);
  send({ play: playing });
}

const position = Glyphwork.bindTransport($('bar'));
// The shared part calls this when a report of the engine is heard. -1 says that it stopped.
function light(at, report) {
  if (at >= 0 && report) showPlace(report.place, report.tempo);
  else rest();
}
function showPlace(place, tempo) {
  const beats = place * BARS * BEATS;
  position.show({ bar: Math.floor(beats / BEATS) + 1, beat: Math.floor(beats % BEATS) + 1 });
  $('tempo').textContent = tempo.toFixed(1);
  line.playhead(place * LENGTH, tempo);
  wave.playhead(((beats % about.beats) / about.beats) * about.frames);
  showLoop(tempo);
}
// While nothing plays: the beginning, and the tempo there.
function rest() {
  position.show({ bar: 1, beat: 1 });
  $('tempo').textContent = trace[0].toFixed(1);
  line.playhead(null);
  wave.playhead(null);
  showLoop(null);
}

// ───────────────────────── the lane ─────────────────────────

const scale = { place: (value) => (value - TEMPOS[0]) / (TEMPOS[1] - TEMPOS[0]), value: (place) => TEMPOS[0] + place * (TEMPOS[1] - TEMPOS[0]) };
// Whole beats a minute, within the range: the engine takes nothing beyond it.
const round = (value) => Math.min(TEMPOS[1], Math.max(TEMPOS[0], Math.round(value)));
$('least').textContent = `${TEMPOS[0]} bpm`;
$('most').textContent = `${TEMPOS[1]} bpm`;

let chosen = null; // the id of a point
const pointOf = (id) => song.find((point) => point.id === id);
function choose(id) {
  chosen = id;
  line.choose(id);
  showButtons();
}

let adding = false;
const line = Glyphwork.bindCurve($('line'), {
  add(at, value) {
    const was = song;
    // It takes over how the point before it goes on: so a new point on a ramp leaves the ramp as it is.
    const shape = song.findLast((point) => point.at < at)?.shape ?? 0;
    const id = nextId++;
    if (!change([...song, { id, at, value: round(value), shape }].sort((a, b) => a.at - b.at))) return null;
    steps.begin(was);
    adding = true;
    return id;
  },
  grab() { steps.begin(); adding = false; return true; },
  // The first point stays at the beginning: the line begins with it.
  move: (id, at, value) => { change(withPoint(id, { at: song[0].id === id ? 0 : at, value: round(value) })); },
  drop: () => steps.step(adding ? 'New point' : 'Point moved'),
  cancel: () => steps.cancel(),
  remove(id) { takeOut(id); },
  select: (id) => choose(id),
}, { label: `Tempo over ${BARS} bars`, scale, format: (value) => `${Math.round(value)} bpm` });

function takeOut(id) {
  if (song[0].id === id) say('The first point stays: the line begins with it.');
  else {
    const was = song;
    if (change(song.filter((point) => point.id !== id))) steps.step('Point taken out', was);
  }
}

// A picture only: the page marks it as one that takes no hand and no key, and the line under it says what it shows.
const wave = Glyphwork.bindWaveform($('wave'), { seek() {} }, { label: 'The drum loop', format: (frame) => `${(frame / about.rate).toFixed(2)} s` });

let trace = [];
function show() {
  trace = new Float32Array(desk.memory.buffer, desk.trace(TRACE), TRACE).slice();
  line.show({ points: song, trace, length: LENGTH, beat: PPQ, beats: BEATS });
  if (!playing) rest();
  showButtons();
}

function showButtons() {
  const point = chosen && pointOf(chosen);
  const last = point && song.at(-1) === point;
  for (const button of $('shapes').querySelectorAll('button')) {
    button.disabled = !point || last;
    button.ariaPressed = Boolean(point && !last && point.shape === Number(button.dataset.shape));
  }
  $('out').disabled = !point || song[0] === point;
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

let quiet;
function say(text) {
  $('status').textContent = text;
  clearTimeout(quiet);
  if (text) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

// ───────────────────────── a file ─────────────────────────

// Made on the desk and not on the audio thread, so the sound goes on meanwhile. The desk has the line and the loop already.
async function wavFile(bits) {
  const rate = drums?.rate ?? context?.sampleRate ?? 48000;
  if (!desk.save(rate, bits, ...levels().levels)) throw new Error(words('refusal'));
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const name = `tempo-track-${BARS}-bars.wav`;
  try {
    saveFile(await wavFile(24), name);
    say(`Saved ${name}`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}

// ───────────────────────── the rest ─────────────────────────

$('play').onclick = press;
for (const button of $('shapes').querySelectorAll('button')) {
  button.onclick = () => {
    const was = song;
    if (change(withPoint(chosen, { shape: Number(button.dataset.shape) }))) steps.step(`${button.textContent} to the next point`, was);
  };
}
$('out').onclick = () => { takeOut(chosen); choose(null); };
$('again').onclick = () => all(example(), 'Start again');
const GRIDS = { '1 bar': BEATS, '1/2 bar': BEATS / 2, '1 beat': 1, '1/2 beat': 1 / 2, Off: 0 }; // in beats
$('grid').append(...Object.keys(GRIDS).map((name) => new Option(name, name)));
$('grid').value = '1 beat';
$('grid').onchange = () => line.setGrid(GRIDS[$('grid').value] * PPQ);
$('grid').onchange();

for (const id of ['notes', 'drums']) {
  Glyphwork.bindSlider($(id), $(`${id}Text`), { unit: '%', home: 80, onInput: () => { if (live) send(levels()); } }).show(80);
}

$('save').onclick = saveSound;
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
$('own').onclick = () => { if (desk.loop_own()) take(); };
// Files can be dragged onto the page. The shared part shows #drop meanwhile, and lets words and links be.
dropFiles(([file]) => openFile(file));

document.addEventListener('keydown', (event) => {
  const { key, target } = event;
  if (key === ' ' && !event.ctrlKey && !event.metaKey && !event.altKey && !['SELECT', 'SUMMARY'].includes(target.tagName)) {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat) press();
  }
});
// Space presses a button when it is let go.
document.addEventListener('keyup', (event) => { if (event.key === ' ' && event.target.tagName === 'BUTTON') event.preventDefault(); });

applied(song);
take();
show();
showPlaying();
if (keep.why) say(keep.why);
