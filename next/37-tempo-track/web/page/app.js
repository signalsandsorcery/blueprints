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

function applied(points) {
  const numbers = numbersOf(points);
  const room = desk.plan_room(numbers.length);
  if (room) new Float64Array(desk.memory.buffer, room, numbers.length).set(numbers);
  return Boolean(room && desk.apply());
}
// Put `next` in the place of the line. If the desk refuses it, the desk has kept the line it had, and the page says why.
function change(next) {
  if (!applied(next)) {
    const why = words('refusal') || `the tempo line has from 1 to ${MOST} points`;
    say(`${why[0].toUpperCase()}${why.slice(1)}.`);
    return false;
  }
  song = next;
  show();
  tell(message);
  return true;
}
const message = () => ({ plan: numbersOf(song) });
const withPoint = (id, more) => song.map((point) => (point.id === id ? { ...point, ...more } : point));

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

let before; // the line as it was when a hand began to change it
const line = Glyphwork.bindCurve($('line'), {
  add(at, value) {
    const was = song;
    // It takes over how the point before it goes on: so a new point on a ramp leaves the ramp as it is.
    const shape = song.findLast((point) => point.at < at)?.shape ?? 0;
    const id = nextId++;
    if (!change([...song, { id, at, value: round(value), shape }].sort((a, b) => a.at - b.at))) return null;
    before = was;
    return id;
  },
  grab() { before = song; return true; },
  // The first point stays at the beginning: the line begins with it.
  move: (id, at, value) => { change(withPoint(id, { at: song[0].id === id ? 0 : at, value: round(value) })); },
  drop() { before = undefined; },
  cancel() { const was = before; before = undefined; if (was) change(was); if (chosen && !pointOf(chosen)) choose(null); },
  remove(id) { takeOut(id); },
  select: (id) => choose(id),
}, { label: `Tempo over ${BARS} bars`, scale, format: (value) => `${Math.round(value)} bpm` });

function takeOut(id) {
  if (song[0].id === id) say('The first point stays: the line begins with it.');
  else change(song.filter((point) => point.id !== id));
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

// ───────────────────────── the rest ─────────────────────────

$('play').onclick = press;
for (const button of $('shapes').querySelectorAll('button')) {
  button.onclick = () => { change(withPoint(chosen, { shape: Number(button.dataset.shape) })); };
}
$('out').onclick = () => { takeOut(chosen); choose(null); };
$('again').onclick = () => { choose(null); change(example()); };
const GRIDS = { '1 bar': BEATS, '1/2 bar': BEATS / 2, '1 beat': 1, '1/2 beat': 1 / 2, Off: 0 }; // in beats
$('grid').append(...Object.keys(GRIDS).map((name) => new Option(name, name)));
$('grid').value = '1 beat';
$('grid').onchange = () => line.setGrid(GRIDS[$('grid').value] * PPQ);
$('grid').onchange();

for (const id of ['notes', 'drums']) {
  Glyphwork.bindSlider($(id), $(`${id}Text`), { unit: '%', home: 80, onInput: () => { if (live) send(levels()); } }).show(80);
}

$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
$('own').onclick = () => { if (desk.loop_own()) take(); };
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFile(event.dataTransfer.files[0]);
});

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
