// ───────────────────────── the mix ─────────────────────────

// The engine's module is used twice: by the browser's audio thread for the sound, and here, where it makes the eight tracks
// and knows their names and our mix.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;
const TRACKS = 8;
const [LEVEL, PAN, ECHO, ROOM, INSERT, MUTE, SOLO] = [0, 1, 2, 3, 4, 5, 6]; // a strip's seven numbers, as the engine takes them
const OFF = -100; // dB
const TOP = 6;

const nameOf = (insert, number) => {
  const bytes = desk.look_up(insert, number);
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.name(), bytes));
};
const names = Array.from({ length: TRACKS }, (_, track) => nameOf(false, track));
const effects = Array.from({ length: 6 }, (_, number) => nameOf(true, number));

const written = (ours) => {
  const number = (track, which) => Math.round(desk.mix(ours, track, which) * 100) / 100;
  return {
    strips: names.map((_, track) => [...[LEVEL, PAN, ECHO, ROOM, INSERT].map((which) => number(track, which)), false, false]),
    master: number(TRACKS, LEVEL),
  };
};
const copy = (mix) => structuredClone(mix);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// The browser keeps the last mix. What it gives back may be from another version of this page.
const KEY = 'mixer.mix';
function kept() {
  try {
    const mix = JSON.parse(localStorage.getItem(KEY));
    const sound = Number.isFinite(mix.master) && mix.strips.length === TRACKS && mix.strips.every((strip) => strip.length === 7
      && strip.every((value, which) => (which < MUTE ? Number.isFinite(value) : typeof value === 'boolean')) && effects[strip[INSERT]]);
    return sound ? mix : undefined;
  } catch { return undefined; }
}

let mix = kept() ?? written(true); // where every knob stands now
let step = copy(mix); // the same when a hand last let go: what Undo goes back to
const past = [];
let future = [];

// A knob is on its way: the engine hears of it at once.
function turn(change) {
  change(mix);
  tell(() => mix);
  showStrips();
}

// The hand let go. All that it did is one step.
function done() {
  if (same(mix, step)) return;
  past.push(step);
  if (past.length > 200) past.shift();
  future = [];
  step = copy(mix);
  settled();
}

const change = (what) => {
  turn(what);
  done();
};

function settled() {
  try { localStorage.setItem(KEY, JSON.stringify(mix)); } catch { /* a private window */ }
  showButtons();
}

function history(from, to) {
  done(); // what a hand still holds is a step of its own
  if (!from.length) return;
  to.push(step);
  step = from.pop();
  mix = copy(step);
  tell(() => mix);
  show();
  settled();
}
const undo = () => history(past, future);
const redo = () => history(future, past);

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The mix is there before the last track is, so that the sound begins with it.
const first = () => [mix];
const level = () => 1; // the master fader is the volume

const makeTrack = (track, rate) => {
  const frames = desk.make(track, rate);
  return new Float32Array(desk.memory.buffer, desk.made(), frames).slice();
};

// The eight tracks, one a turn, so that the page goes on drawing.
async function bring({ context: { sampleRate }, node }) {
  for (let track = 0; track < TRACKS; track++) {
    await new Promise((next) => setTimeout(next));
    const sound = makeTrack(track, sampleRate);
    node.port.postMessage({ sound }, [sound.buffer]);
  }
}

// The mixer with its tracks, once it is ready to play.
async function ready() {
  const running = await open();
  await (running.tracks ??= bring(running));
  return running;
}

async function press() {
  setPlaying(!playing);
  const mine = presses;
  let running;
  try { running = await ready(); } catch { return; } // the shared part has said why
  if (running !== live || mine !== presses) return;
  send({ play: playing });
  if (playing) requestAnimationFrame(follow);
}

// The engine gives back the memory of effects that have gone when it gets a message, also when no hand moves.
setInterval(() => { if (playing) live?.node.port.postMessage({ tend: true }); }, 250);

// ───────────────────────── a file ─────────────────────────

// The second round of the four bars, so that it goes round as they do. It is made here and not on the audio thread, so the
// sound goes on meanwhile. The file has the mix as it is when Save is pressed.
async function wavFile(bits) {
  const sampleRate = context?.sampleRate ?? 48000;
  if (!desk.start(sampleRate)) throw new Error(`the engine does not run at ${sampleRate} Hz`);
  mix.strips.forEach((strip, track) => desk.strip(track, ...strip));
  desk.apply(mix.master);
  for (let track = 0; track < TRACKS; track++) {
    await new Promise((next) => setTimeout(next));
    desk.make(track, sampleRate);
    desk.take_made();
  }
  if (!desk.save(bits)) throw new Error('the engine cannot play it');
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const name = 'mixer-4-bars.wav';
  say('Making the file');
  try {
    saveFile(await wavFile(24), name);
    say(`Saved ${name}`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}

// ───────────────────────── the meters ─────────────────────────

const SILENCE = Array.from({ length: 4 * (TRACKS + 1) }, () => 0);
// The shared part calls this when a reading of the meters is heard.
function light(reading, report) {
  const meters = reading < 0 ? SILENCE : report.meters;
  strips.forEach(({ meter }, n) => {
    const [left, right, leftAverage, rightAverage] = meters.slice(4 * n);
    meter.show([{ peak: left, rms: leftAverage }, { peak: right, rms: rightAverage }]);
  });
  if (report) $('place').style.setProperty('--at', report.place);
}

// ───────────────────────── the strips ─────────────────────────

const taper = Glyphwork.levelScale(OFF, TOP);
const decibels = (value, digits) => (value <= OFF ? 'off' : `${value.toFixed(digits).replace('-', '−')} dB`);

function makeStrip(track) {
  const made = document.importNode($('strip').content.firstElementChild, true);
  const one = (selector) => made.querySelector(selector);
  const master = track === TRACKS;
  const name = master ? 'Master' : names[track];
  made.ariaLabel = name;
  one('h2').textContent = name;
  made.classList.toggle('master', master);

  const knob = (bind, box, what, options) => {
    const input = one(`${box} input`);
    input.ariaLabel = `${name} ${what}`;
    return bind(input, one(`${box} output`), { unit: '', onEnd: done, ...options });
  };
  const fader = knob(Glyphwork.bindFader, '.level', 'level', {
    scale: taper, home: 0, format: (value) => decibels(value, 1),
    onInput: (value) => turn((mix) => { if (master) mix.master = value; else mix.strips[track][LEVEL] = value; }),
  });
  const meter = Glyphwork.bindMeter(one('canvas'), { low: OFF, high: TOP, scale: taper, inset: Glyphwork.FADER_CAP / 2 });
  if (master) {
    for (const part of ['.insert', '.knobs', '.switches']) one(part).remove();
    return { made, meter, show: () => fader.show(mix.master) };
  }

  const set = (which) => (value) => turn((mix) => { mix.strips[track][which] = value; });
  const send = { scale: taper, home: OFF, format: (value) => decibels(value, 0) };
  const knobs = [
    [LEVEL, fader],
    [PAN, knob(Glyphwork.bindPan, '[data-knob=pan]', 'pan', { onInput: set(PAN) })],
    [ECHO, knob(Glyphwork.bindKnob, '[data-knob=echo]', 'echo', { ...send, onInput: set(ECHO) })],
    [ROOM, knob(Glyphwork.bindKnob, '[data-knob=room]', 'room', { ...send, onInput: set(ROOM) })],
  ];
  const insert = one('.insert');
  insert.ariaLabel = `${name} effect`;
  insert.append(...effects.map((effect, number) => new Option(number ? effect : 'No effect', number)));
  insert.onchange = () => change((mix) => { mix.strips[track][INSERT] = Number(insert.value); });
  const switches = [[MUTE, one('.mute'), 'mute'], [SOLO, one('.solo'), 'solo']];
  for (const [which, button, word] of switches) {
    button.ariaLabel = `${name} ${word}`;
    button.title = word === 'mute' ? 'Mute' : 'Solo';
    button.onclick = () => change((mix) => { mix.strips[track][which] = !mix.strips[track][which]; });
  }
  return {
    made, meter,
    show() {
      const strip = mix.strips[track];
      for (const [which, dial] of knobs) dial.show(strip[which]);
      insert.value = strip[INSERT];
    },
    showSwitches(alone) {
      const strip = mix.strips[track];
      for (const [which, button] of switches) button.ariaPressed = strip[which];
      made.classList.toggle('silent', strip[MUTE] || (alone && !strip[SOLO]));
    },
  };
}
const strips = Array.from({ length: TRACKS + 1 }, (_, track) => makeStrip(track));
$('desk').append(...strips.map(({ made }) => made));

function show() {
  for (const strip of strips) strip.show();
  showStrips();
}
function showStrips() {
  const alone = mix.strips.some((strip) => strip[SOLO]);
  for (const strip of strips) strip.showSwitches?.(alone);
}
function showButtons() {
  $('undo').disabled = !past.length;
  $('redo').disabled = !future.length;
  $('ours').ariaPressed = same(mix, written(true));
  $('flat').ariaPressed = same(mix, written(false));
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

// ───────────────────────── hands ─────────────────────────

$('play').onclick = press;
$('save').onclick = saveSound;
$('undo').onclick = undo;
$('redo').onclick = redo;
for (const [id, ours] of [['ours', true], ['flat', false]]) {
  $(id).onclick = () => {
    change((mix) => Object.assign(mix, written(ours)));
    show();
  };
}

function typed(event) {
  if (event.altKey) return;
  const key = event.key.toLowerCase();
  const inList = event.target instanceof HTMLSelectElement;
  if (event.ctrlKey || event.metaKey) {
    if (event.type === 'keyup' || !['z', 'y'].includes(key)) return;
    event.preventDefault();
    if (key === 'y' || event.shiftKey) redo();
    else undo();
  } else if (inList) {
    // The letters and Space choose an effect there.
  } else if (key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (event.type === 'keydown' && !event.repeat) press();
  } else if (event.type === 'keydown' && !event.repeat && ['m', 's'].includes(key)) {
    document.activeElement.closest('.strip')?.querySelector(key === 'm' ? '.mute' : '.solo')?.click();
  }
}
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);

show();
showButtons();
showPlaying();
