// ───────────────────────── the pattern ─────────────────────────

// The pads in the engine's order, with the hue each is drawn in.
const PADS = [
  ['Kick', 48], ['Snare', 22], ['Closed hat', 195], ['Open hat', 215],
  ['Clap', 0], ['Low tom', 85], ['High tom', 115], ['Rim', 250],
];
const STEPS = 16;
const VALUES = ['off', 'hit', 'accent'];
// A bar of 3/4 is as long as one of 6/8. The first has three beats, the second has two. `beats` are the steps they start on.
const METERS = {
  '4/4': { steps: 16, beats: [0, 4, 8, 12] },
  '3/4': { steps: 12, beats: [0, 4, 8] },
  '6/8': { steps: 12, beats: [0, 6] },
};
// How the address says it. 78 was 7/8, which the page had before: such a beat opens in 4/4 with all its steps.
const IN_THE_ADDRESS = { 44: '4/4', 34: '3/4', 68: '6/8', 78: '4/4' };

const row = (text = '') => Array.from({ length: STEPS }, (_, i) => '.xX'.indexOf(text[i] ?? '.'));
const beat = (meter, tempo, swing, rows) => ({ meter, tempo, swing, steps: PADS.map((_, pad) => row(rows[pad])) });

// A style is a beat and the kit that suits it. `src/style.rs` has the same ones for the terminal.
const STYLES = {
  Rock: { kit: 'Acoustic', beat: beat('4/4', 112, 50, [
    'X...x..x..x.x...', '....X.......X..x', 'x.x.x.x.x.x.x...', '..............x.']) },
  House: { kit: 'Electronic', beat: beat('4/4', 124, 54, [
    'X...X...X...X...', '', 'x..xx..xx..xx..x', '..X...X...X...X.', '....X.......X...', '', '', '.......x..x.....']) },
  'Hip hop': { kit: 'Trap', beat: beat('4/4', 82, 62, [
    'X.x....x..X..x..', '....X....x..X...', 'xxx.x.x.xxx.x.x.', '.......x........', '....x.......x...', '', '', '.....x........x.']) },
  Swing: { kit: 'Acoustic', beat: beat('4/4', 90, 64, [
    'X..x...x..X.....', '....X..x.x..X...', 'x.xxx.x.x.xxx.x.', '......x.........', '', '', '', '...........x...x']) },
  Waltz: { kit: 'Acoustic', beat: beat('3/4', 132, 50, [
    'X.........x.', '....x...x..x', 'x...X.x.X.x.', '', '', '', '', '......x.....']) },
  Ballad: { kit: 'Synth', beat: beat('6/8', 87, 50, [
    'X...x.....x.', '......X....x', 'X.x.x.X.x.x.', '', '......x.....']) },
};
const EMPTY_STEPS = () => PADS.map(() => row());

const copy = (p) => ({ ...p, steps: p.steps.map((r) => [...r]) });
const same = (a, b) => write(a) === write(b);
const between = (x, low, high) => Math.min(high, Math.max(low, Math.round(x)));

// A pattern as text for the address and for storage: version, meter, tempo, swing, then each pad's steps as one number
// with a digit from 0 to 2 for each step, written in base 36.
function write({ meter, tempo, swing, steps }) {
  const rows = steps.map((r) => r.reduce((n, value) => n * 3 + value, 0).toString(36));
  return ['1', meter.replace('/', ''), tempo, swing, rows.join('.')].join('-');
}

// The other way. Null for anything that is not a pattern: an address is typed, cut off and edited by people.
function read(text) {
  const [version, meter, tempo, swing, rows] = (text ?? '').split('-');
  const numbers = (rows ?? '').split('.').map((r) => (/^[0-9a-z]{1,6}$/.test(r) ? parseInt(r, 36) : NaN));
  const good = version === '1' && Object.hasOwn(IN_THE_ADDRESS, meter) && /^\d+$/.test(tempo) && /^\d+$/.test(swing)
    && numbers.length === PADS.length && numbers.every((n) => n < 3 ** STEPS);
  if (!good) return null;
  return {
    meter: IN_THE_ADDRESS[meter],
    tempo: between(+tempo, 30, 300),
    swing: between(+swing, 50, 75),
    steps: numbers.map((n) => Array.from({ length: STEPS }, (_, i) => Math.floor(n / 3 ** (STEPS - 1 - i)) % 3)),
  };
}

// ───────────────────────── the sounds ─────────────────────────

// Each drum has eight samples, numbered from 1, and a synthesized sound, 0. A kit is a named choice for all drums.
const SAMPLES = 8;
const kit = (number) => PADS.map(() => number);
const KITS = { Acoustic: kit(1), Electronic: kit(2), Trap: kit(3), Synth: kit(0) };
const RECENT = 4; // a sound does not come back until this many others have been on its drum
const UNDO = 200;

let sounds = KITS.Acoustic;
let recent = sounds.map((number) => [number]); // for each drum the sounds heard last, the one that is on at the end
let before = []; // what Undo goes back to: the beat and the sounds before each change of either
let dragged; // the slider that is being moved: all of one move is one change

function another(pad) {
  const fresh = Array.from({ length: SAMPLES }, (_, i) => i + 1).filter((number) => !recent[pad].includes(number));
  return fresh[Math.floor(Math.random() * fresh.length)];
}

function putOn(next) {
  next.forEach((number, pad) => {
    if (number !== sounds[pad]) recent[pad] = [...recent[pad], number].slice(-RECENT);
  });
  sounds = next;
}

// The pattern and the sounds as text for the address and for storage: after the pattern one digit for each drum. An
// address without them has the first kit.
const address = () => (sounds.every((number) => number === 1) ? write(pattern) : `${write(pattern)}-${sounds.join('')}`);
const DIGITS = /^[0-8]{8}$/;
function readSounds(text) {
  const digits = (text ?? '').split('-')[5] ?? '';
  return DIGITS.test(digits) ? [...digits].map(Number) : KITS.Acoustic;
}

// ───────────────────────── keeping it ─────────────────────────

// Storage throws when the browser has switched it off for this page.
const store = {
  get(key) { try { return localStorage.getItem(`drum-machine.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`drum-machine.${key}`, value); } catch { /* the address still has it */ } },
};

// The page's address has the beat and its sounds, and so has the browser.
const keep = keepInAddress('drum-machine.pattern', {
  write: address,
  read(text) {
    const linked = read(text);
    const [, , , , , digits, more] = text.split('-');
    if (more !== undefined || (digits !== undefined && !DIGITS.test(digits))) return null; // cut off or added to
    return linked && { pattern: linked, sounds: readSounds(text) };
  },
  onLink: (linked) => choose(linked, ''),
});
let pattern = keep.opened?.pattern ?? copy(STYLES.Rock.beat);
putOn(keep.opened?.sounds ?? KITS.Acoustic);

// ───────────────────────── the page ─────────────────────────

const pads = [];
const shuffles = [];
const lamps = [];
let board; // the steps

function make(tag, className, attributes = {}, ...children) {
  const element = document.createElement(tag);
  element.className = className;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
}

function build() {
  lamps.push(...Array.from({ length: STEPS }, () => make('div', 'lamp')));
  $('grid').before(make('div', 'lamps', { 'aria-hidden': true }, ...lamps));

  PADS.forEach(([name], pad) => {
    const strike = make('button', 'pad', { 'aria-label': `${name}, play` }, name);
    // On the way down, not on release: a drum answers at once.
    strike.addEventListener('pointerdown', (event) => { if (event.button === 0) hit(pad); });
    // Enter and screen readers press with no pointer.
    strike.addEventListener('click', (event) => { if (event.detail === 0) hit(pad); });
    pads.push(strike);
    const shuffle = make('button', 'shuffle', {
      'aria-label': `${name}, another sound`, title: `Another sound (Shift ${pad + 1})`,
    });
    shuffle.append($('crossed').content.cloneNode(true));
    shuffle.addEventListener('click', () => shuffleOne(pad));
    shuffles.push(shuffle);
  });

  // Glyphwork's rows of steps: tapped, drawn over with one stroke, or walked through with the arrows, which lead to the two buttons as
  // well. All of one stroke has the same `stroke`, so it is one change for Undo. Space and the digits stay the page's: they are Play and
  // the drums.
  let stroke;
  board = Glyphwork.bindSteps($('grid'), {
    rows: PADS.map(([name], pad) => ({ name, head: [shuffles[pad], pads[pad]] })),
    ...METERS[pattern.meter],
    levels: VALUES,
    spaceAndDigits: false,
    onStroke: (phase) => {
      if (phase === 'start') stroke = {};
      else drawn();
    },
    onChange: (pad, step, value) => change(() => { pattern.steps[pad][step] = value; }, stroke),
  });
  $('grid').querySelectorAll('[role=row]').forEach((row, pad) => row.style.setProperty('--hue', PADS[pad][1]));

  for (const [name, style] of Object.entries(STYLES)) {
    const button = make('button', '', {}, name);
    button.onclick = () => choose({ pattern: style.beat, sounds: KITS[style.kit] }, leaving());
    $('beats').append(button);
  }
  for (const [name, numbers] of Object.entries(KITS)) {
    const button = make('button', '', {}, name);
    button.onclick = () => choose({ pattern, sounds: numbers }, `${name} drums`);
    $('kits').append(button);
  }
  $('shuffleAll').prepend($('crossed').content.cloneNode(true));
}

// A stroke is over. Escape took back what it drew, and then there is nothing for Undo.
function drawn() {
  dragged = undefined;
  if (before.length && same(before.at(-1).pattern, pattern) && `${before.at(-1).sounds}` === `${sounds}`) before.pop();
  $('undo').disabled = !before.length;
}

function show() {
  const { steps, beats } = METERS[pattern.meter];
  if ($('grid').dataset.meter !== pattern.meter) board.shape({ steps, beats });
  $('grid').dataset.meter = pattern.meter;
  pattern.steps.forEach((line, pad) => line.forEach((value, step) => board.set(pad, step, value)));
  $('grid').previousSibling.style.setProperty('--steps', steps);
  lamps.forEach((lamp, step) => {
    lamp.hidden = step >= steps;
    lamp.classList.toggle('beat', beats.includes(step));
    lamp.replaceChildren(beats.includes(step) ? make('b', '', {}, `${beats.indexOf(step) + 1}`) : make('i', ''));
  });
  for (const id of ['tempo', 'swing']) dials[id].show(pattern[id]);
  for (const button of $('meter').children) button.ariaPressed = button.dataset.meter === pattern.meter;
  for (const button of $('beats').children) button.ariaPressed = same(STYLES[button.textContent].beat, pattern);
  for (const button of $('kits').children) button.ariaPressed = `${KITS[button.textContent]}` === `${sounds}`;
  $('undo').disabled = !before.length;
}

// Before the beat or the sounds change.
function remember(was = { pattern: copy(pattern), sounds }) {
  before = [...before, was].slice(-UNDO);
}

// A change of the beat. `dial` is the slider it comes from.
function change(edit, dial) {
  const was = { pattern: copy(pattern), sounds };
  edit();
  if (!same(was.pattern, pattern) && !(dial && dial === dragged)) remember(was);
  dragged = dial;
  say('');
  show();
  keep.save();
  tell(() => ({ pattern }));
}

// A style takes the place of the beat. Whoever drew that beat is told where it went.
function leaving() {
  const drawn = pattern.steps.flat().some(Boolean) && !Object.values(STYLES).some(({ beat }) => same(beat, pattern));
  return drawn ? 'Undo brings back your own beat.' : '';
}

// Another beat, other sounds, or both.
function choose(next, message) {
  if (same(next.pattern, pattern) && `${next.sounds}` === `${sounds}`) return;
  remember();
  hear(next, message);
}

function undo() {
  if (before.length) hear(before.pop(), 'Back to how it was before');
}

// Another beat is heard from where the bar is now. If only sounds change, the drums that have others are heard at once:
// while it plays at their next step, and otherwise, or if they have no step, as a hit.
const waiting = new Set();
function hear(next, message) {
  const changed = PADS.map((_, pad) => pad).filter((pad) => next.sounds[pad] !== sounds[pad]);
  const beatToo = !same(next.pattern, pattern);
  pattern = copy(next.pattern);
  putOn(next.sounds);
  dragged = undefined;
  say(message);
  show();
  keep.save();
  if (beatToo) {
    // At once and not with the next picture, so that the beat and its sounds come together.
    tell(() => ({ pattern }));
    sendLast();
  }
  if (playing || live) send({ tap: { sounds } });
  const { steps } = METERS[pattern.meter];
  const silent = changed.filter((pad) => !playing || !pattern.steps[pad].slice(0, steps).some(Boolean));
  // Several drums one after another, so that each is heard. A new choice cuts the last one's short.
  waiting.forEach(clearTimeout);
  waiting.clear();
  if (beatToo) return;
  (playing ? silent.slice(0, 1) : silent).forEach((pad, n) => {
    if (n === 0) hit(pad);
    else waiting.add(setTimeout(() => { if (!playing) hit(pad); }, n * 110));
  });
}

function shuffleOne(pad) {
  const next = sounds.with(pad, another(pad));
  choose({ pattern, sounds: next }, `${PADS[pad][0]}: sound ${next[pad]} of ${SAMPLES}`);
}

// What the shared part asks a page for.
const first = () => [{ pattern }, { tap: { sounds } }];
const level = () => ($('volume').value / 100) ** 2;

function hit(pad, value = 2) {
  send({ tap: { sounds, pad, value } });
  flash(pad);
}

function flash(pad) {
  pads[pad].classList.add('struck');
  clearTimeout(pads[pad].timer);
  pads[pad].timer = setTimeout(() => pads[pad].classList.remove('struck'), 110);
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

function light(step) {
  lamps[lit]?.classList.remove('lit');
  lamps[step]?.classList.add('lit');
  board.light(step < 0 ? null : step);
  if (step >= 0) PADS.forEach((_, pad) => { if (pattern.steps[pad][step]) flash(pad); });
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

async function share() {
  keep.put();
  try {
    await navigator.clipboard.writeText(location.href);
    say('Link copied. It holds the pattern and the sounds.');
  } catch {
    say('This browser did not allow copying. The page’s address is the link.');
  }
}

// ───────────────────────── a file ─────────────────────────

const BARS = 4; // in a file

// The engine's module once more, on this page, where it makes the file. It is told the beat as the one on the audio thread is.
let desk;
async function wavFile(bits) {
  desk ??= (await WebAssembly.instantiate(wasm)).instance.exports;
  const { steps, meter, tempo, swing } = pattern;
  desk.start(context?.sampleRate ?? 48000);
  steps.forEach((row, pad) => row.forEach((value, step) => desk.set_step(pad, step, value)));
  desk.apply(...meter.split('/').map(Number), tempo * 1000, swing);
  desk.choose(+sounds.join(''));
  if (!desk.save(BARS, bits)) throw new Error('there is no beat yet');
  return wavInPieces(desk);
}
const fileName = () => {
  const [style] = Object.entries(STYLES).find(([, { beat }]) => same(beat, pattern)) ?? ['Drum'];
  return `${style.toLowerCase().replace(' ', '-')}-beat-${pattern.tempo}bpm-${pattern.meter.replace('/', '-')}-${BARS}-bars.wav`;
};

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const name = fileName();
  try {
    saveFile(await wavFile(24), name);
    say(`Saved ${name}`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}

function key(event) {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat && event.type === 'keydown') toggle();
    return;
  }
  if (event.type === 'keyup') return;
  // The key and not its character: with Shift that is another one, and which depends on the keyboard.
  const drum = /^(?:Digit|Numpad)([1-8])$/.exec(event.code);
  if (drum && !event.repeat) (event.shiftKey ? shuffleOne : hit)(drum[1] - 1);
}

// The sliders are Glyphwork's too: each writes its value beside it, for a screen reader too. All of one drag has the same `id`, so
// it is one change for Undo.
const drags = (id) => (value) => change(() => { pattern[id] = value; }, id);
const dials = {
  tempo: Glyphwork.bindSlider($('tempo'), $('tempoText'), { unit: 'bpm', onInput: drags('tempo') }),
  swing: Glyphwork.bindSlider($('swing'), $('swingText'), { unit: '%', onInput: drags('swing') }),
  volume: Glyphwork.bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); } }),
};
dials.volume.show(store.get('volume') ?? 80);
build();
show();

$('play').onclick = toggle;
for (const id of ['tempo', 'swing']) $(id).onchange = () => { dragged = undefined; }; // let go
for (const button of $('meter').children) {
  button.onclick = () => change(() => { pattern.meter = button.dataset.meter; });
}
$('clear').onclick = () => change(() => { pattern.steps = EMPTY_STEPS(); });
$('share').onclick = share;
$('save').onclick = saveSound;
$('shuffleAll').onclick = () => choose({ pattern, sounds: PADS.map((_, pad) => another(pad)) }, 'Another sound for every drum');
$('undo').onclick = undo;
document.addEventListener('keydown', key);
document.addEventListener('keyup', key);
if (keep.why) say(keep.why);
