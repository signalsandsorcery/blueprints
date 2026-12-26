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
// Knobs that some settings leave without work: they are drawn dim, so that nobody turns one and wonders. They still turn.
const IDLE = {
  width: () => choiceOf('shape') !== 'Pulse',
  glide: () => choiceOf('voices') !== 'One',
  lfo: () => values[numberOf.vibrato] === 0 && values[numberOf.wobble] === 0,
};
const choiceOf = (id) => table[numberOf[id]].choices[values[numberOf[id]]];
const UNITS = { None: '', Hertz: 'Hz', Seconds: 's', Semitones: 'st', Percent: '%', Decibels: 'dB' };
const KEYS = { low: 48, high: 84 }; // three octaves around middle C

// ───────────────────────── the widgets ─────────────────────────

// The widgets are Glyphwork's. The build puts its file before this script, and it defines `Glyphwork`.
//
// - bindKnob(input, output, { unit, home, format, onInput }) gives { show(value) }. bindSlider has the same call, so a
//   page that wants sliders changes one word.
// - bindKeyboard(element, { low, high, onDown(key, velocity), onUp(key) }) gives { show(key, on) }. It also plays from
//   the computer's letters.
// - bindLine(canvas, { low, high, zero, marks }) gives { show(values) }: one line from left to right.
const { bindKnob, bindKeyboard, bindLine } = Glyphwork;

function make(tag, className, attributes = {}, ...children) {
  const element = document.createElement(tag);
  element.className = className;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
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
  for (const [place, ids] of Object.entries(PANELS)) {
    // Not found by an id: a control's id may be a panel's name, as `voices` is.
    const panel = document.querySelector(`[data-panel=${place}]`);
    const before = panel.querySelector('canvas');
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
        dials.set(number, bindKnob(input, output, {
          unit: UNITS[unit],
          home: kit.position_of(number, start),
          format: (way) => words(kit.value_at(number, way), unit),
          onInput: (way) => set(number, kit.value_at(number, way)),
        }));
      }
      panel.insertBefore(control, before);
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
  for (const [id, idle] of Object.entries(IDLE)) $(id).parentElement.classList.toggle('idle', idle());
  // Taken out of the engine's memory at once: a later call may move it.
  const line = (at) => Float32Array.from(new Float32Array(kit.memory.buffer, at, kit.points()));
  shown.wave = line(kit.wave());
  shown.curve = line(kit.curve(context?.sampleRate ?? 48000));
  lines.wave.show(shown.wave);
  lines.curve.show(shown.curve);
  // A drawing is for the eye. Its label says the same in words.
  const chosen = (id) => choiceOf(id).toLowerCase();
  $('wave').setAttribute('aria-label', `Two cycles of the oscillator's wave: ${chosen('shape')}`);
  const cutoff = words(values[numberOf.cutoff], 'Hertz');
  $('curve').setAttribute('aria-label', `What the filter lets through from 20 Hz to 20 kHz: ${chosen('kind')} pass at ${cutoff} Hz`);
}

function set(number, value) {
  values[number] = value;
  show();
  tell(() => ({ values }));
}

// ───────────────────────── playing ─────────────────────────

// A key is its own note: the key's number names the note for the engine. The widget says how hard a key was struck
// from 1 to 127, and the engine wants 0 to 1.
const keyboard = bindKeyboard($('keyboard'), {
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
