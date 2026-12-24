// ───────────────────────── the engine, for what the page shows ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here to ask it about the controls and
// for the two drawings. So there is one table and one filter formula, in Rust, and this page only shows them.
const { instance: { exports: kit } } = await WebAssembly.instantiate(wasm);

// Every control of the synth: { id, name, min, max, start, unit, curve, choices }, in the engine's order. The engine
// writes the text first: writing can move its memory, so the memory is looked at only afterwards.
const length = kit.controls();
const table = JSON.parse(new TextDecoder().decode(new Uint8Array(kit.memory.buffer, kit.text(), length)));
const numberOf = Object.fromEntries(table.map(({ id }, number) => [id, number]));
const values = table.map(({ start }) => start);

// Which controls stand in which panel of the page.
const PANELS = {
  oscillator: ['shape', 'width', 'noise'],
  filter: ['kind', 'cutoff', 'resonance', 'sweep'],
  envelope: ['attack', 'decay', 'sustain', 'release'],
  modulation: ['lfo', 'vibrato', 'wobble'],
  voices: ['voices', 'glide', 'volume'],
};
const UNITS = { None: '', Hertz: 'Hz', Seconds: 's', Semitones: 'st', Percent: '%', Decibels: 'dB' };
const KEYS = { low: 48, high: 84 }; // three octaves around middle C

// ───────────────────────── the widgets ─────────────────────────

// The widgets are Glyphwork's. The build puts its file before this script, and it defines `Glyphwork`.
//
// - A control is a slider today, and a knob as soon as Glyphwork has one: both take
//   (element, output, { unit, home, format, onInput }) and give { show(value) }.
// - The keyboard takes (element, { low, high, onDown(key, velocity), onUp(key) }) and gives { show(key, on) }. It
//   also plays from the computer's letters.
// - The two drawings want a line view: (canvas, { low, high, zero, marks }) that gives { show(values) }. Glyphwork has
//   none yet, so the plainest thing with that call stands in below. It can go when the widget is there.
const bindDial = Glyphwork.bindKnob ?? Glyphwork.bindSlider;
const bindLine = Glyphwork.bindLine ?? plainLine;

function make(tag, className, attributes = {}, ...children) {
  const element = document.createElement(tag);
  element.className = className;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
}

// One line from left to right between `low` and `high`, a base line at `zero`, and an upright line at each of `marks`,
// which are places from 0 to 1.
function plainLine(canvas, { low, high, zero, marks = [] }) {
  const pen = canvas.getContext('2d');
  return {
    show(line) {
      const dense = window.devicePixelRatio || 1;
      const [width, height] = [canvas.clientWidth * dense, canvas.clientHeight * dense];
      if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
      const y = (value) => height * (1 - (Math.min(high, Math.max(low, value)) - low) / (high - low));
      const style = getComputedStyle(canvas);
      pen.clearRect(0, 0, width, height);
      pen.lineWidth = dense;
      pen.strokeStyle = style.getPropertyValue('--grid').trim();
      pen.beginPath();
      pen.moveTo(0, y(zero));
      pen.lineTo(width, y(zero));
      for (const mark of marks) { pen.moveTo(mark * width, 0); pen.lineTo(mark * width, height); }
      pen.stroke();
      pen.lineWidth = 2 * dense;
      pen.strokeStyle = style.color;
      pen.beginPath();
      line.forEach((value, n) => pen.lineTo((n / (line.length - 1)) * width, y(value)));
      pen.stroke();
    },
  };
}

// ───────────────────────── the page ─────────────────────────

// A value as a person reads it.
function words(value, unit) {
  if (unit === 'Percent') return String(Math.round(value * 100));
  if (unit === 'Hertz') return value < 100 ? value.toFixed(1) : String(Math.round(value));
  if (unit === 'Seconds') return value.toFixed(value < 0.1 ? 3 : 2);
  return value.toFixed(unit === 'Semitones' ? 1 : 2);
}

const dials = new Map(); // a control's number → its widget
const shown = {}; // the numbers drawn last, for whoever wants to look

// The upright lines of the filter's drawing: 100 Hz, 1 kHz and 10 kHz, between 20 Hz and 20 kHz.
const marks = [100, 1000, 10000].map((hz) => Math.log(hz / 20) / Math.log(1000));
const lines = {
  wave: bindLine($('wave'), { low: -1.2, high: 1.2, zero: 0 }),
  curve: bindLine($('curve'), { low: -48, high: 24, zero: 0, marks }),
};

function build() {
  for (const [panel, ids] of Object.entries(PANELS)) {
    const before = $(panel).querySelector('canvas');
    for (const id of ids) {
      const number = numberOf[id];
      const { name, start, unit, choices } = table[number];
      let control;
      if (choices.length) {
        control = make('div', 'choice', { role: 'group', 'aria-label': name, id });
        choices.forEach((choice, value) => {
          const button = make('button', '', {}, choice);
          button.onclick = () => set(number, value);
          control.append(button);
        });
      } else {
        // The widget works on the knob's way from 0 to 1. The engine says which value that is.
        const input = make('input', '', { id, type: 'range', min: 0, max: 1, step: 0.001, value: kit.position_of(number, start) });
        const output = make('output', '', { for: id });
        control = make('div', 'dial', {}, make('label', '', { for: id }, name), output, input);
        dials.set(number, bindDial(input, output, {
          unit: UNITS[unit],
          home: kit.position_of(number, start),
          format: (way) => words(kit.value_at(number, way), unit),
          onInput: (way) => set(number, kit.value_at(number, way)),
        }));
      }
      $(panel).insertBefore(control, before);
    }
  }
}

// Everything the page shows, from `values`.
function show() {
  table.forEach(({ id, choices }, number) => {
    kit.show(number, values[number]);
    if (choices.length) [...$(id).children].forEach((button, value) => { button.ariaPressed = value === values[number]; });
    else dials.get(number).show(kit.position_of(number, values[number]));
  });
  // Taken out of the engine's memory at once: a later call may move it.
  const line = (at) => Float32Array.from(new Float32Array(kit.memory.buffer, at, kit.points()));
  shown.wave = line(kit.wave());
  shown.curve = line(kit.curve(context?.sampleRate ?? 48000));
  lines.wave.show(shown.wave);
  lines.curve.show(shown.curve);
}

function set(number, value) {
  values[number] = value;
  show();
  tell(() => ({ values }));
}

// ───────────────────────── playing ─────────────────────────

// A key is its own note: the key's number names the note for the engine. The widget says how hard a key was struck
// from 1 to 127, and the engine wants 0 to 1.
const keyboard = Glyphwork.bindKeyboard($('keyboard'), {
  ...KEYS,
  onDown: (key, velocity) => send({ tap: { id: key, key, velocity: velocity / 127 } }),
  onUp: (key) => send({ tap: { id: key } }),
});

document.addEventListener('keydown', (event) => {
  if (event.code !== 'Space' || event.target.closest?.('button, input')) return;
  event.preventDefault();
  toggle();
});

$('play').onclick = toggle;

// ───────────────────────── what sound.js asks of a page ─────────────────────────

// The messages the engine takes before its first block: where every knob stands.
function first() {
  return [{ values }];
}

// The synth has its own volume control, so the page adds none.
function level() {
  return 1;
}

// The tune's step that is heard: its top note is lit on the keyboard. -1 when the tune does not play.
function light(step) {
  if (lit >= 0) keyboard.show(kit.tune_key(lit), false);
  if (step >= 0) keyboard.show(kit.tune_key(step), true);
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').setAttribute('aria-label', playing ? 'Stop the tune' : 'Play the tune');
}

function say(text) {
  $('status').textContent = text;
}

build();
show();
showPlaying();
window.addEventListener('resize', show);
