const $ = (id) => document.getElementById(id);

// ───────────────────────── the pattern ─────────────────────────

// The pads in the engine's order, with the hue each is drawn in.
const PADS = [
  ['Kick', 48], ['Snare', 22], ['Closed hat', 195], ['Open hat', 215],
  ['Clap', 0], ['Low tom', 85], ['High tom', 115], ['Rim', 250],
];
const STEPS = 16;
const VALUES = ['off', 'hit', 'accent'];
const METERS = {
  '4/4': { steps: 16, groups: [0, 4, 8, 12] },
  '7/8': { steps: 14, groups: [0, 4, 8] }, // two, two and three eighth notes
};

const row = (text = '') => Array.from({ length: STEPS }, (_, i) => '.xX'.indexOf(text[i] ?? '.'));
const beat = (meter, tempo, swing, rows) => ({ meter, tempo, swing, steps: PADS.map((_, pad) => row(rows[pad])) });

const BEATS = {
  Rock: beat('4/4', 112, 50, [
    'X...x..x..x.x...', '....X.......X..x', 'x.x.x.x.x.x.x...', '..............x.']),
  House: beat('4/4', 124, 54, [
    'X...X...X...X...', '', 'x..xx..xx..xx..x', '..X...X...X...X.', '....X.......X...', '', '', '.......x..x.....']),
  Swing: beat('4/4', 90, 64, [
    'X..x...x..X.....', '....X..x.x..X...', 'x.xxx.x.x.xxx.x.', '......x.........', '', '', '', '...........x...x']),
  Seven: beat('7/8', 132, 50, [
    'X.....x.X.....', '....X.......X.', 'x.x.x.x.x.x.x.', '', '', '..........x..x', '...........x..', '......x.......']),
};
const EMPTY_STEPS = () => PADS.map(() => row());

const copy = (p) => ({ ...p, steps: p.steps.map((r) => [...r]) });
const same = (a, b) => write(a) === write(b);
const between = (x, low, high) => Math.min(high, Math.max(low, Math.round(x)));

// A pattern as text for the address and for storage: version, meter, tempo, swing, then each pad's steps as one number
// with a digit from 0 to 2 for each step, written in base 36.
function write({ meter, tempo, swing, steps }) {
  const rows = steps.map((r) => r.reduce((n, value) => n * 3 + value, 0).toString(36));
  return ['1', meter === '7/8' ? '78' : '44', tempo, swing, rows.join('.')].join('-');
}

// The other way. Null for anything that is not a pattern: an address is typed, cut off and edited by people.
function read(text) {
  const [version, meter, tempo, swing, rows] = (text ?? '').split('-');
  const numbers = (rows ?? '').split('.').map((r) => (/^[0-9a-z]{1,6}$/.test(r) ? parseInt(r, 36) : NaN));
  const good = version === '1' && ['44', '78'].includes(meter) && /^\d+$/.test(tempo) && /^\d+$/.test(swing)
    && numbers.length === PADS.length && numbers.every((n) => n < 3 ** STEPS);
  if (!good) return null;
  return {
    meter: meter === '78' ? '7/8' : '4/4',
    tempo: between(+tempo, 30, 300),
    swing: between(+swing, 50, 75),
    steps: numbers.map((n) => Array.from({ length: STEPS }, (_, i) => Math.floor(n / 3 ** (STEPS - 1 - i)) % 3)),
  };
}

// ───────────────────────── keeping it ─────────────────────────

// Storage throws when the browser has switched it off for this page.
const store = {
  get(key) { try { return localStorage.getItem(`drum-machine.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`drum-machine.${key}`, value); } catch { /* the address still has it */ } },
};

let pattern = read(location.hash.slice(1)) ?? read(store.get('pattern')) ?? copy(BEATS.Rock);

let saving;
function save() {
  clearTimeout(saving);
  const text = write(pattern);
  store.set('pattern', text);
  // Browsers limit how often a page may change its address, and a slider changes the pattern sixty times a second.
  saving = setTimeout(() => history.replaceState(null, '', `#${text}`), 250);
}

// ───────────────────────── the sound ─────────────────────────

const text = (id) => $(id).textContent;
const wasm = Uint8Array.from(atob(text('engine').trim()), (c) => c.charCodeAt(0)).buffer;

// The engine as a node in `context`. `first` are messages it takes before its first block.
async function drumMachine(context, first) {
  // A data: address and not a blob: one, which browsers refuse to a page opened from a file.
  await context.audioWorklet.addModule(`data:text/javascript,${encodeURIComponent(text('worklet'))}`);
  return new AudioWorkletNode(context, 'drum-machine', {
    numberOfInputs: 0, outputChannelCount: [2], processorOptions: { wasm, first },
  });
}

let playing = false;
let sound; // a promise of { context, node, volume }, made at the first press: browsers want a person to start sound
let context;
let live; // the same once it is ready
let coming = []; // steps the engine has announced that are not heard yet
let lit = -1;

function open() {
  sound ??= (async () => {
    if (!isSecureContext || !window.AudioWorkletNode) {
      throw new Error('this browser plays it only from a web address that starts with https.');
    }
    // iPhones play a page through the ringer switch unless it says that it is music.
    if (navigator.audioSession) navigator.audioSession.type = 'playback';
    context = new AudioContext({ latencyHint: 'interactive' });
    context.resume(); // still inside the press, which is when a phone allows it
    const node = await drumMachine(context, [{ pattern }]);
    const volume = new GainNode(context, { gain: level() });
    node.connect(volume).connect(context.destination);
    node.port.onmessage = ({ data }) => {
      if (data.refused) say('The engine refused that change.');
      else if (data.from !== undefined) coming = coming.filter(({ frame }) => frame < data.from);
      else coming.push(data);
    };
    node.onprocessorerror = () => say('The sound stopped. Reload the page to start it again.');
    live = { context, node, volume };
    // The pattern may have changed while the engine started.
    node.port.postMessage({ pattern });
    return live;
  })();
  sound.catch((error) => {
    say(`No sound: ${error.message}`);
    sound = undefined;
    setPlaying(false);
  });
  return sound;
}

async function send(message) {
  const { node } = await open();
  // Not awaited: it settles only when the browser lets the page play.
  if (context.state !== 'running') context.resume();
  node.port.postMessage(message);
}

// Safari lets a finger start sound when it is lifted, not when it lands, and a pad is struck when it lands.
document.addEventListener('click', () => { if (context && context.state !== 'running') context.resume(); });

// A locked phone, a call or another app can stop the sound, and not every browser starts it again. When the page is
// looked at, ask for it. If it still stands still, let go of it: the next press makes a new one, inside that press.
document.addEventListener('visibilitychange', async () => {
  if (document.hidden || !live) return;
  const was = live;
  was.context.resume();
  const at = was.context.currentTime;
  await new Promise((done) => setTimeout(done, 400));
  if (document.hidden || live !== was || was.context.currentTime > at) return;
  was.node.port.onmessage = null;
  was.context.close();
  sound = live = context = undefined;
  coming = [];
  readings = [];
  light(-1);
  setPlaying(false);
});

const level = () => ($('volume').value / 100) ** 2;

// The context's time at the loudspeaker, in seconds, less the page's own clock. The context renders ahead of what is
// heard, by up to a third of a second with some wireless headphones, so a light that followed `currentTime` would run
// early.
function clockReading({ context }) {
  const { contextTime = 0, performanceTime = 0 } = context.getOutputTimestamp?.() ?? {};
  const reckoned = context.currentTime - (context.outputLatency || context.baseLatency || 0) - performance.now() / 1000;
  // A context that has just started says 0 for a moment, long before anything is heard. And not every browser takes the
  // loudspeaker's delay into this answer, so the later of the two is used.
  return contextTime > 0 && performanceTime > 0 ? Math.min(contextTime - performanceTime / 1000, reckoned) : reckoned;
}

// The frame at the loudspeaker now. Single readings jump by some milliseconds when the computer is busy, so this takes
// the latest-running of the last half second: the light may then be a few milliseconds behind, but not ahead.
let readings = [];
function heardFrame(running) {
  readings.push(clockReading(running));
  if (readings.length > 30) readings.shift();
  return (Math.min(...readings) + performance.now() / 1000) * running.context.sampleRate;
}

// ───────────────────────── the page ─────────────────────────

const cells = []; // cells[pad][step] = { box, button }
const pads = [];
const lamps = [];
let cursor = { pad: 0, step: 0 }; // the one place in the grid that Tab goes to; step -1 is the pad

function make(tag, className, attributes = {}, ...children) {
  const element = document.createElement(tag);
  element.className = className;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
}

function build() {
  const lampRow = Array.from({ length: STEPS }, () => make('div', 'cell lamp'));
  lamps.push(...lampRow);
  $('grid').before(make('div', 'row lamps', { 'aria-hidden': true }, make('span', ''), make('div', 'steps', {}, ...lampRow)));
  $('grid').previousSibling.style.marginBottom = '4px';

  PADS.forEach(([name, hue], pad) => {
    const strike = make('button', 'pad', { tabindex: -1, 'aria-label': `${name}, play` }, name);
    // On the way down, not on release: a drum answers at once.
    strike.addEventListener('pointerdown', (event) => { if (event.button === 0) hit(pad); });
    // Enter and screen readers press with no pointer.
    strike.addEventListener('click', (event) => { if (event.detail === 0) hit(pad); });
    strike.addEventListener('focus', () => { cursor = { pad, step: -1 }; rove(); });
    pads.push(strike);
    const line = Array.from({ length: STEPS }, (_, step) => {
      const button = make('button', 'step', { tabindex: -1 });
      button.addEventListener('click', () => change(() => { pattern.steps[pad][step] = (pattern.steps[pad][step] + 1) % 3; }));
      button.addEventListener('focus', () => { cursor = { pad, step }; rove(); });
      return { button, box: make('div', 'cell', { role: 'gridcell' }, button) };
    });
    cells.push(line);
    // The boxes that only place things are hidden from screen readers, so the grid is rows of cells to them.
    $('grid').append(make('div', 'row', { role: 'row', style: `--hue:${hue}` },
      make('div', '', { role: 'rowheader' }, strike),
      make('div', 'steps', { role: 'presentation' }, ...line.map(({ box }) => box))));
  });

  for (const name of Object.keys(BEATS)) {
    const button = make('button', '', {}, name);
    button.onclick = () => change(() => { pattern = copy(BEATS[name]); });
    $('beats').append(button);
  }
}

const buttonAt = ({ pad, step }) => (step < 0 ? pads[pad] : cells[pad][step].button);

function rove() {
  for (const button of $('grid').querySelectorAll('[tabindex="0"]')) button.tabIndex = -1;
  buttonAt(cursor).tabIndex = 0;
}

function show() {
  const { steps, groups } = METERS[pattern.meter];
  cells.forEach((line, pad) => line.forEach(({ box, button }, step) => {
    const value = pattern.steps[pad][step];
    button.dataset.value = value;
    button.setAttribute('aria-label', `${PADS[pad][0]}, step ${step + 1}, ${VALUES[value]}`);
    place(box, step);
  }));
  lamps.forEach((lamp, step) => {
    place(lamp, step);
    const beatStarts = step % 4 === 0;
    lamp.replaceChildren(beatStarts ? make('b', '', {}, `${step / 4 + 1}`) : make('i', ''));
  });
  function place(box, step) {
    box.hidden = step >= steps;
    box.classList.toggle('first', groups.includes(step));
    box.classList.toggle('strong', groups.filter((g) => g <= step).length % 2 === 1);
  }
  if (cursor.step >= steps) { cursor.step = steps - 1; rove(); }

  dial('tempo', pattern.tempo, 'bpm');
  dial('swing', pattern.swing, '%');
  for (const button of $('meter').children) button.ariaPressed = button.dataset.meter === pattern.meter;
  for (const button of $('beats').children) button.ariaPressed = same(BEATS[button.textContent], pattern);
}

function dial(id, value, unit) {
  const input = $(id);
  input.value = value;
  input.style.setProperty('--at', `${(100 * (value - input.min)) / (input.max - input.min)}%`);
  $(`${id}Text`).replaceChildren(`${value} `, make('small', '', {}, unit));
  input.setAttribute('aria-valuetext', `${value} ${unit}`);
}

let sending = false;
function change(edit) {
  edit();
  say('');
  show();
  save();
  // At most one message for each picture: a slider can move many times between two.
  if (live && !sending) {
    sending = true;
    requestAnimationFrame(() => { sending = false; live.node.port.postMessage({ pattern }); });
  }
}

function hit(pad, value = 2) {
  send({ tap: { pad, value } });
  flash(pad);
}

function flash(pad) {
  pads[pad].classList.add('struck');
  clearTimeout(pads[pad].timer);
  pads[pad].timer = setTimeout(() => pads[pad].classList.remove('struck'), 110);
}

function setPlaying(on) {
  playing = on;
  $('play').ariaPressed = on;
  $('play').ariaLabel = on ? 'Stop' : 'Play';
}

function toggle() {
  setPlaying(!playing);
  send({ play: playing });
  if (playing) requestAnimationFrame(follow);
}

// Move the light to the step that is heard now.
function follow() {
  if (live) {
    const heard = heardFrame(live);
    let next;
    while (coming.length && coming[0].frame <= heard) next = coming.shift();
    if (next) light(next.step);
  }
  if (playing || lit >= 0 || coming.length) requestAnimationFrame(follow);
}

function light(step) {
  const column = (at) => [lamps[at], ...cells.map((line) => line[at].box)];
  if (lit >= 0) for (const box of column(lit)) box.classList.remove('lit');
  if (step >= 0) {
    for (const box of column(step)) box.classList.add('lit');
    PADS.forEach((_, pad) => { if (pattern.steps[pad][step]) flash(pad); });
  }
  lit = step;
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

async function share() {
  clearTimeout(saving);
  history.replaceState(null, '', `#${write(pattern)}`);
  try {
    await navigator.clipboard.writeText(location.href);
    say('Link copied. It holds the whole pattern.');
  } catch {
    say('This browser did not allow copying. The page’s address is the link.');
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
  if (/^[1-8]$/.test(event.key)) {
    if (!event.repeat) hit(event.key - 1);
    return;
  }
  if (!$('grid').contains(event.target)) return;
  const { steps } = METERS[pattern.meter];
  const { pad, step } = cursor;
  const to = {
    ArrowLeft: { pad, step: Math.max(-1, step - 1) },
    ArrowRight: { pad, step: Math.min(steps - 1, step + 1) },
    ArrowUp: { pad: Math.max(0, pad - 1), step },
    ArrowDown: { pad: Math.min(PADS.length - 1, pad + 1), step },
    Home: { pad, step: 0 },
    End: { pad, step: steps - 1 },
  }[event.key];
  if (!to) return;
  event.preventDefault();
  buttonAt(to).focus();
}

build();
show();
rove();
$('volume').value = store.get('volume') ?? 80;
dial('volume', $('volume').value, '%');

$('play').onclick = toggle;
$('tempo').oninput = () => change(() => { pattern.tempo = +$('tempo').value; });
$('swing').oninput = () => change(() => { pattern.swing = +$('swing').value; });
$('volume').oninput = () => {
  dial('volume', $('volume').value, '%');
  store.set('volume', $('volume').value);
  live?.volume.gain.setTargetAtTime(level(), live.context.currentTime, 0.01);
};
for (const button of $('meter').children) {
  button.onclick = () => change(() => { pattern.meter = button.dataset.meter; });
}
$('clear').onclick = () => change(() => { pattern.steps = EMPTY_STEPS(); });
$('share').onclick = share;
document.addEventListener('keydown', key);
document.addEventListener('keyup', key);
// Another link opened in this tab changes only the part after the #.
addEventListener('hashchange', () => {
  const linked = read(location.hash.slice(1));
  if (linked) change(() => { pattern = linked; });
});
