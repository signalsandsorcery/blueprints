// ───────────────────────── the curves ─────────────────────────

// The engine's module is used twice: by the browser's audio thread for the sound, and here, where it says what a curve gives, so that
// the page draws what is heard. The points are plain data of this page, and each change of them goes to both as one list of numbers.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;

const words = (of) => {
  const length = desk[of]();
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), length));
};
const { bars: BARS, beats: BEATS, ppq: PPQ, tempo: TEMPOS, params: PARAMS } = JSON.parse(words('about'));
const LENGTH = BARS * BEATS * PPQ;
const SHAPES = ['hold', 'line', 'bent']; // from a point to the next one, by their numbers
const TRACE = 400; // how many values of a curve are drawn

let nextId = 1;
// The tempo, and for each parameter its points from left to right: { id, at, value, shape }.
let song = read([...new Float64Array(desk.memory.buffer, ...((count) => [desk.plan(), count])(desk.example()))]);
function read(numbers) {
  let n = 1;
  const curves = PARAMS.map(() => Array.from({ length: numbers[n++] }, () => ({ id: nextId++, at: numbers[n++], value: numbers[n++], shape: numbers[n++] })));
  return { tempo: numbers[0], curves };
}
const numbersOf = ({ tempo, curves }) => Float64Array.from([tempo, ...curves.flatMap((points) => [points.length, ...points.flatMap(({ at, value, shape }) => [at, value, shape])])]);

function taken(numbers) {
  const room = desk.plan_room(numbers.length);
  if (room) new Float64Array(desk.memory.buffer, room, numbers.length).set(numbers);
  return Boolean(room && desk.apply());
}
const applied = (next) => taken(numbersOf(next));
// Put `next` in the place of what is there. If the engine refuses it, everything stays, and the page says why.
function change(next) {
  if (!applied(next)) {
    const why = words('refusal') || 'there is no room for more points';
    say(`${why[0].toUpperCase()}${why.slice(1)}.`);
    applied(song);
    return false;
  }
  song = next;
  show();
  keep.save();
  tell(message);
  return true;
}
const message = () => ({ plan: numbersOf(song), params: PARAMS.length });
const withCurve = (param, points) => ({ ...song, curves: song.curves.map((old, n) => (n === param ? points : old)) });
const withPoint = (param, id, more) => withCurve(param, song.curves[param].map((point) => (point.id === id ? { ...point, ...more } : point)));

// ───────── Undo ─────────

const steps = keepSteps({
  now: () => song,
  go(was) {
    change(was);
    if (chosen && !pointOf(chosen)) choose(null);
  },
});

// ───────── keeping it ─────────

// The page's address has the curves, as the row of numbers that the engine takes. The engine says whether they can be.
const written = () => numbersToText(numbersOf(song));
const keep = keepInAddress('automation.curves', {
  write: written,
  read(text) {
    const numbers = textToNumbers(text);
    return numbers && taken(numbers) ? read(numbers) : null;
  },
  onLink(linked) {
    const was = song;
    choose(null);
    if (change(linked)) steps.step('Another link', was);
  },
});
const own = song; // the curves that the page comes with: Undo goes back to them
if (keep.opened) {
  song = keep.opened;
  steps.step('The curves from before', own);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The level is one of the curves, so there is no volume besides.
const first = () => [message()];
const level = () => 1;

const press = () => toggle();

// The shared part calls this when a report of the engine is heard. -1 says that it stopped.
let begun = false;
function light(at, report) {
  if (at >= 0 && playing) {
    begun = true;
    PARAMS.forEach((_, n) => showValue(n, report.values[n], report.held[n], report.place * LENGTH));
  } else if (!playing || begun) rest();
}
// What the curves begin with, while nothing plays.
function rest() {
  begun = false;
  PARAMS.forEach((_, n) => { if (!hands.has(n)) showValue(n, traces[n][0], false, null); });
}

// ───────── a hand on a knob ─────────

const hands = new Map(); // param: what lets go of it later
function hold(param, value) {
  clearTimeout(hands.get(param));
  hands.set(param, undefined);
  lanes[param].lane.classList.add('held');
  if (live) send({ hold: [param, value] });
  if (!playing) say(`While it plays, your hand on a knob comes before its curve.`);
}
function release(param, soon) {
  clearTimeout(hands.get(param));
  const now = () => {
    hands.delete(param);
    if (live) send({ letGo: param });
    if (!playing) rest();
  };
  // An arrow key has no hand that stays: the value is heard for a moment.
  if (soon) hands.set(param, setTimeout(now, 1200)); else now();
}

// ───────────────────────── the lanes ─────────────────────────

const HUES = [150, 24, 205, 290];
const three = (value) => Number(value.toPrecision(3));
function formatOf({ id, unit }) {
  if (unit === 'Hz') return (value) => (value >= 1000 ? `${three(value / 1000)}k` : String(three(value)));
  if (id === 'pan') return (value) => (Math.abs(value) < 0.005 ? 'middle' : `${Math.round(100 * Math.abs(value))} ${value < 0 ? 'left' : 'right'}`);
  if (unit === 'dB') return (value) => value.toFixed(1);
  return (value) => String(three(value));
}
const scaleOf = ({ min, max, factors }) => (factors ? Glyphwork.ratioScale(min, max) : { place: (value) => (value - min) / (max - min), value: (place) => min + place * (max - min) });
// Within the range also after rounding: the engine takes nothing beyond it.
const roundOf = ({ min, max }) => (value) => Math.min(max, Math.max(min, Number(value.toPrecision(4))));

let chosen = null; // { param, id }
const pointOf = ({ param, id }) => song.curves[param].find((point) => point.id === id);
function choose(next) {
  chosen = next;
  lanes.forEach(({ curve }, param) => curve.choose(next?.param === param ? next.id : null));
  showButtons();
}

const lanes = PARAMS.map((rule, param) => {
  const lane = document.importNode($('lane').content, true).firstElementChild;
  const [label, input, output] = lane.querySelector('.turn').children;
  const { name, unit } = rule;
  const [format, scale, round] = [formatOf(rule), scaleOf(rule), roundOf(rule)];
  lane.style.setProperty('--hue', HUES[param % HUES.length]);
  lane.ariaLabel = name;
  label.textContent = name;
  label.htmlFor = input.id = `knob-${rule.id}`;
  Object.assign(input, { min: rule.min, max: rule.max, step: 'any' });
  input.ariaLabel = `${name} by hand`;
  let byHand = false; // and not by an arrow key
  input.addEventListener('pointerdown', () => { byHand = true; });
  input.addEventListener('keydown', () => { byHand = false; });
  const knob = Glyphwork.bindKnob(input, output, { unit, format, scale, onInput: (value) => hold(param, round(value)), onEnd: () => release(param, !byHand) });
  $('lanes').append(lane);
  const words = (value) => `${format(value)}${unit && ` ${unit}`}`;
  const curve = Glyphwork.bindCurve(lane.querySelector('.curve'), {
    add(at, value) {
      const was = song;
      const points = song.curves[param];
      // It takes over how the point before it goes on: so a new point on a line leaves the line as it is.
      const shape = points.findLast((point) => point.at < at)?.shape ?? points[0]?.shape ?? 1;
      const id = nextId++;
      if (!change(withCurve(param, [...points, { id, at, value: round(value), shape }].sort((a, b) => a.at - b.at)))) return null;
      steps.begin(was);
      adding = true;
      return id;
    },
    grab() { steps.begin(); adding = false; return true; },
    move: (id, at, value) => { change(withPoint(param, id, { at, value: round(value) })); },
    drop: () => steps.step(`${name}, ${adding ? 'new point' : 'move'}`),
    cancel: () => steps.cancel(),
    remove(id) { const was = song; if (change(withCurve(param, song.curves[param].filter((point) => point.id !== id)))) steps.step(`${name}, point taken out`, was); },
    select: (id) => choose(id === null ? null : { param, id }),
  }, { label: `${name} over ${BARS} bars`, scale, format: words, ...(rule.min < 0 && rule.max > 0 && !unit ? { zero: 0 } : {}) });
  return { lane, knob, curve };
});
let adding = false;

let traces = [];
function show() {
  traces = PARAMS.map((_, param) => new Float32Array(desk.memory.buffer, desk.trace(param, TRACE), TRACE).slice());
  lanes.forEach(({ curve }, param) => curve.show({ points: song.curves[param], trace: traces[param], length: LENGTH, beat: PPQ, beats: BEATS }));
  tempo.show(song.tempo);
  if (!playing) rest();
  showButtons();
}
function showValue(param, value, held, at) {
  const { lane, knob, curve } = lanes[param];
  // The knob goes with its curve. Under a hand it is where the hand has it.
  if (!hands.has(param)) knob.show(value);
  lane.classList.toggle('held', held || hands.has(param));
  curve.playhead(at, value);
}

function showButtons() {
  const point = chosen && pointOf(chosen);
  const last = point && song.curves[chosen.param].at(-1) === point;
  for (const button of $('shapes').querySelectorAll('button')) {
    const shape = Number(button.dataset.shape);
    button.disabled = !point || last || !PARAMS[chosen.param].shapes.includes(SHAPES[shape]);
    button.ariaPressed = Boolean(point && !last && point.shape === shape);
  }
  $('out').disabled = !point;
  $('clear').disabled = !chosen || !song.curves[chosen.param].length;
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

// ───────────────────────── a file ─────────────────────────

// Made here and not on the audio thread, so the sound goes on meanwhile. The curves are the page's own instance's already.
async function wavFile(bits) {
  if (!desk.save(context?.sampleRate ?? 48000, bits)) throw new Error(words('refusal'));
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const name = `automation-${BARS}-bars-${song.tempo}bpm.wav`;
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
$('save').onclick = saveSound;
for (const button of $('shapes').querySelectorAll('button')) {
  button.onclick = () => {
    const was = song;
    const { param, id } = chosen;
    if (change(withPoint(param, id, { shape: Number(button.dataset.shape) }))) steps.step(`${PARAMS[param].name}, ${button.textContent.toLowerCase()}`, was);
  };
}
$('out').onclick = () => {
  const { param, id } = chosen;
  const was = song;
  if (change(withCurve(param, song.curves[param].filter((point) => point.id !== id)))) steps.step(`${PARAMS[param].name}, point taken out`, was);
  choose(null);
};
$('clear').onclick = () => {
  const { param } = chosen;
  const was = song;
  if (change(withCurve(param, []))) steps.step(`${PARAMS[param].name}, emptied`, was);
  choose(null);
};
const GRIDS = { '1/4': 1, '1/8': 1 / 2, '1/16': 1 / 4, '1/32': 1 / 8, Off: 0 }; // in beats
$('grid').append(...Object.keys(GRIDS).map((name) => new Option(name, name)));
$('grid').value = '1/16';
$('grid').onchange = () => { for (const { curve } of lanes) curve.setGrid(GRIDS[$('grid').value] * PPQ); };
$('grid').onchange();

Object.assign($('tempo'), { min: TEMPOS[0], max: TEMPOS[1], value: song.tempo });
const tempo = Glyphwork.bindSlider($('tempo'), $('tempoText'), {
  unit: 'bpm', home: own.tempo,
  onInput: (value) => { steps.begin(); change({ ...song, tempo: value }); },
  onEnd: () => steps.step('Tempo'),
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
show();
showPlaying();
if (keep.why) say(keep.why);
