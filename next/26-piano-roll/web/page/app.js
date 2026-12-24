// ───────────────────────── the clip ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, where it holds the notes and does every
// edit. After an edit the audio thread gets one short list of numbers.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;

// The engine's words: the name of the step that `undo` or `redo` would do, why a file was refused, and so on. Empty: none.
function words(of) {
  const bytes = desk[of]();
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), bytes));
}
const stepName = (word) => words(`${word}_name`);
const PPQ = desk.ppq(); // ticks in a quarter note

const store = {
  get(key) { try { return localStorage.getItem(`piano-roll.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`piano-roll.${key}`, value); } catch { /* a private window */ } },
};

const GRIDS = { '1/4': 1, '1/8': 1 / 2, '1/8 T': 1 / 3, '1/16': 1 / 4, '1/16 T': 1 / 6, '1/32': 1 / 8, Off: 0 }; // in quarter notes
const METERS = ['4/4', '3/4', '2/4', '5/4', '6/8', '7/8', '9/8', '12/8'];

let chosen = []; // the ids of the chosen notes
let begins = 0; // the tick at which Play begins
let looping = true;
let grid = GRIDS[store.get('grid')] ?? GRIDS['1/16'];
const gridTicks = () => Math.round(grid * PPQ);
const beatTicks = () => (PPQ * 4) / desk.unit();

function notes() {
  const count = desk.notes();
  // The address first: asking for it can move the memory.
  const list = new Float64Array(desk.memory.buffer, desk.note_list(), 5 * count);
  return Array.from({ length: count }, (_, n) => {
    const [id, start, length, key, velocity] = list.subarray(5 * n, 5 * n + 5);
    return { id, start, length, key, velocity };
  });
}

// The notes that the last edit made. They are the ones chosen next.
const made = () => {
  const count = desk.made();
  return [...new Uint32Array(desk.memory.buffer, desk.made_list(), count)];
};

// Run an edit of the chosen notes, and say `what` was done, or `not` when nothing is different after it.
function edit(run, what = '', not = '') {
  const room = desk.chosen_room(chosen.length);
  new Uint32Array(desk.memory.buffer, room, chosen.length).set(chosen);
  const done = run();
  // Also when nothing came of it: notes that a hand still held were let go of first.
  changed(done ? what : not);
  return done;
}

function changed(what = '') {
  turned = false;
  show();
  tell(() => ({ plan: plan() }));
  say(what);
}

function make(run, what, not) {
  if (edit(run, what, not)) choose(made());
}

function history(word) {
  const name = stepName(word);
  if (name && desk[word]()) changed(`${name} ${word === 'undo' ? 'taken back' : 'done again'}`);
}

function plan() {
  const count = desk.pack();
  return new Float64Array(desk.memory.buffer, desk.plan(), count).slice();
}

// Behind the chosen notes, on the next beat, so that a rhythm goes on.
function duplicate() {
  const those = notes().filter(({ id }) => chosen.includes(id));
  if (!those.length) return;
  const from = Math.min(...those.map(({ start }) => start));
  const to = Math.max(...those.map(({ start, length }) => start + length));
  make(() => desk.duplicate(Math.ceil((to - from) / beatTicks() - 1e-9) * beatTicks()), 'Duplicated', 'There is no room behind them');
}

const count = (number) => `${number} note${number === 1 ? '' : 's'}`;

// ───────────────────────── MIDI files ─────────────────────────

let fileName = 'piano-roll.mid';
// The example, and the notes as they are in each file that was saved or opened. While these are here, nothing is lost with the page.
const kept = new Set([String(plan())]);
const isKept = () => kept.has(String(plan()));

function save() {
  const length = desk.save_file();
  if (!length) return say('These notes cannot be saved.');
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([new Uint8Array(desk.memory.buffer, desk.file(), length).slice()], { type: 'audio/midi' }));
  link.download = fileName;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60000);
  kept.add(String(plan()));
  return say(`${count(desk.notes())} saved as ${fileName}`);
}

// The notes of the file take the place of those here. That is one step, so Undo brings the old ones back.
async function openFile(file) {
  // The engine says how large a file can be. A larger one is not even read.
  if (!desk.file_room(Math.min(file.size, 2 ** 31))) return say(`Not opened: ${file.name} is too large`, 15);
  let bytes;
  try { bytes = new Uint8Array(await file.arrayBuffer()); } catch { return say(`Not opened: ${file.name} cannot be read`, 15); }
  // Asked for again: the notes may have been worked on while the file was read.
  const room = desk.file_room(bytes.length);
  new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  const wasKept = isKept();
  if (!desk.open_file()) return say(`Not opened: ${words('reason')}`, 15);
  // Undo still has notes that are in no file: then the page goes on asking before it is left.
  if (wasKept) kept.add(String(plan()));
  fileName = `${file.name.replace(/\.[^.]*$/, '') || 'piano-roll'}.mid`;
  choose([]);
  roll.mark(begins = 0);
  const gone = words('left_out');
  changed();
  roll.fit();
  return say(`${file.name}: ${count(desk.notes())}${gone && `. Left out: ${gone}`}`, gone ? 15 : 6);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for.
const first = () => [{ plan: plan() }, { loop: looping }];
const level = () => ($('volume').value / 100) ** 2;

let place; // the engine's last report that is heard: { frame, at, perFrame }
let begun = false; // whether what Play asked for last is heard yet

async function play(at) {
  begun = false;
  setPlaying(true);
  const mine = presses;
  try { await open(); } catch { return; } // the shared part has said why
  if (mine !== presses) return; // another press came while the sound was starting
  send({ play: at });
  requestAnimationFrame(follow);
  requestAnimationFrame(animate);
}

function halt() {
  setPlaying(false);
  if (live) send({ play: false });
  coming = [];
  place = undefined;
  roll.playhead(null);
}

const press = () => (playing ? halt() : play(begins));

// The shared part calls this when a report of the engine is heard.
function light(step, report) {
  place = step >= 0 && playing ? report : undefined;
  if (step >= 0) begun = true;
  // It came to the end. Before anything is heard, this is still the last Stop, and Play was pressed since.
  else if (begun && playing && report) halt();
}

function animate() {
  if (!playing) return;
  if (place && live) {
    const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
    const at = place.at + Math.max(0, heard - place.frame) * place.perFrame;
    // The report of a new round comes a picture after its end.
    roll.playhead(looping ? at % desk.length() : Math.min(at, desk.length() - 1));
  }
  requestAnimationFrame(animate);
}

// A key that is heard while it is held, whether or not the clip plays.
let sounding;
function tap(key) {
  if (sounding !== undefined) send({ tap: { key: sounding, up: true } });
  sounding = key ?? undefined;
  if (key !== null) send({ tap: { key, velocity: 100 } });
}

// ───────────────────────── showing ─────────────────────────

const roll = Glyphwork.bindPianoRoll($('roll'), {
  select: choose,
  add: ({ start, length, key }) => make(() => desk.add(start, length, key, 100), '', 'There is no room for another note'),
  remove: () => remove(),
  grab: () => edit(desk.grab),
  drag: (ticks, keys) => { desk.drag(ticks, keys); changed(); },
  stretch: (ticks) => { desk.stretch(ticks); changed(); },
  bend: (velocity) => { desk.bend(velocity); changed(); },
  drop: () => { desk.drop(); changed(); },
  cancel: () => { desk.cancel(); changed(); },
  tap,
  seek: (tick) => {
    begins = grid ? Math.floor(tick / gridTicks()) * gridTicks() : Math.round(tick);
    roll.mark(begins);
    if (playing) send({ play: begins });
  },
});

function remove() {
  const gone = chosen.length;
  if (gone && edit(desk.remove, `${count(gone)} deleted`)) choose([]);
}

function choose(ids) {
  chosen = [...ids];
  roll.choose(chosen);
  showButtons();
}

function show() {
  const now = notes();
  const there = new Set(now.map(({ id }) => id));
  choose(chosen.filter((id) => there.has(id)));
  roll.show({ notes: now, length: desk.length(), beat: beatTicks(), beats: desk.beats() });
  if (begins >= desk.length()) roll.mark(begins = 0);
  tempo.show(desk.tempo());
  $('bars').value = desk.bars();
  $('meter').value = `${desk.beats()}/${desk.unit()}`;
}

function showButtons() {
  for (const id of ['remove', 'duplicate', 'quantize']) $(id).disabled = !chosen.length;
  $('quantize').disabled ||= !grid;
  for (const word of ['undo', 'redo']) {
    $(word).title = stepName(word);
    $(word).disabled = !$(word).title;
  }
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

let quiet;
function say(message, seconds = 6) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, seconds * 1000);
}

// ───────────────────────── hands ─────────────────────────

const slider = (id, unit, home, onInput, onEnd) => Glyphwork.bindSlider($(id), $(`${id}Text`), { unit, home, onInput, onEnd });
// Each tempo on the way is heard, and all of them are one step: the last one takes the place of the one before. After any
// other change in between it does not, or it would take that change back.
let turned = false;
const tempo = slider('tempo', 'bpm', 120, (value) => {
  if (turned) desk.undo();
  const done = desk.set_tempo(value);
  changed();
  turned = done;
}, () => { turned = false; });
$('volume').value = store.get('volume') ?? 80;
slider('volume', '%', 80, (value) => {
  store.set('volume', value);
  setLevel();
});

const option = (text) => new Option(text, text);
$('grid').append(...Object.keys(GRIDS).map(option));
$('grid').value = Object.keys(GRIDS).find((name) => GRIDS[name] === grid);
$('grid').onchange = () => {
  grid = GRIDS[$('grid').value];
  store.set('grid', $('grid').value);
  roll.setGrid(gridTicks());
  showButtons();
};
$('bars').append(...Array.from({ length: 16 }, (_, n) => option(n + 1)));
$('bars').onchange = () => { edit(() => desk.set_bars(+$('bars').value)); show(); };
$('meter').append(...METERS.map(option));
$('meter').onchange = () => { edit(() => desk.set_meter(...$('meter').value.split('/').map(Number))); show(); };

$('play').onclick = press;
$('loop').onclick = () => {
  looping = !looping;
  $('loop').ariaPressed = looping;
  if (live) send({ loop: looping });
};
$('saveFile').onclick = save;
$('openFile').onclick = () => $('file').click();
$('file').onchange = () => {
  const [file] = $('file').files;
  if (file) openFile(file);
  $('file').value = ''; // so that the same file can be chosen again
};
const holdsFile = ({ dataTransfer }) => dataTransfer?.types.includes('Files');
for (const type of ['dragenter', 'dragover', 'dragleave', 'drop']) {
  document.addEventListener(type, (event) => {
    if (!holdsFile(event)) return;
    event.preventDefault(); // or the browser leaves the page for the file
    document.body.classList.toggle('dropping', type === 'dragenter' || type === 'dragover');
    if (type === 'drop' && event.dataTransfer.files[0]) openFile(event.dataTransfer.files[0]);
  });
}
$('undo').onclick = () => history('undo');
$('redo').onclick = () => history('redo');
$('remove').onclick = remove;
$('duplicate').onclick = duplicate;
$('quantize').onclick = () => edit(() => desk.quantize(gridTicks(), 1), 'Quantized', 'They are on the grid');
$('closer').onclick = () => roll.zoom(1.6);
$('wider').onclick = () => roll.zoom(1 / 1.6);
$('all').onclick = () => roll.fit();
const tools = document.querySelectorAll('[data-tool]');
for (const button of tools) {
  button.onclick = () => {
    roll.setTool(button.dataset.tool);
    for (const one of tools) one.ariaPressed = one === button;
  };
}

const COMMAND_KEYS = {
  a: () => choose(notes().map(({ id }) => id)),
  c: () => edit(desk.copy) && say(`${count(chosen.length)} copied`),
  x: () => edit(desk.copy) && remove(),
  v: () => make(() => desk.paste(begins), 'Pasted', 'There is nothing to paste, or no room for it'),
  d: duplicate,
  z: ({ shiftKey }) => history(shiftKey ? 'redo' : 'undo'),
  y: () => history('redo'),
  o: () => $('file').click(),
  s: save,
};
function typed(event) {
  if (event.altKey) return;
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  if (event.ctrlKey || event.metaKey) {
    if (event.type === 'keyup' || !Object.hasOwn(COMMAND_KEYS, key)) return;
    event.preventDefault();
    COMMAND_KEYS[key](event);
  } else if (key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (event.type === 'keydown' && !event.repeat) press();
  } else if ((key === 'Delete' || key === 'Backspace') && event.type === 'keydown') remove();
}
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('beforeunload', (event) => { if (!isKept()) event.preventDefault(); });

roll.setGrid(gridTicks());
show();
showPlaying();
