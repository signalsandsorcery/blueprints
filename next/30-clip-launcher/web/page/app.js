// ───────────────────────── the grid ─────────────────────────

// The engine's module is used twice: by the browser's audio thread for the sound, and here, where it knows the names, draws
// the loops, writes down what was played and saves it.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;
const [TRACKS, SCENES, BEATS] = [5, 5, 4];
const [CLIP, SCENE, STOP, STOP_ALL, LEAVE, HALT] = [0, 1, 2, 3, 4, 5]; // what can be pressed, as the engine numbers it
const [TOOK, WAITS, LEFT, BEGAN, ROUND, ENDED, BEAT, NOTHING] = [0, 1, 2, 3, 4, 5, 6, 8]; // what it reports

const written = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));
const nameOf = (track, scene) => (desk.name(track, scene) ? written() : '');

let tempo = Number($('tempo').value);
desk.set_up(48000, tempo);

// What each track does, as far as it is heard: the scene that plays, and the one that waits, -1 for the track's end.
const tracks = Array.from({ length: TRACKS }, () => ({ plays: undefined, waits: undefined, at: 0 }));

function button(className, text) {
  const made = document.createElement('button');
  made.className = className;
  made.append(...text);
  return made;
}
function part(name, className, text = '') {
  const made = document.createElement(name);
  made.className = className;
  made.textContent = text;
  return made;
}

function makeCell(track, scene) {
  const name = nameOf(track, scene);
  if (!name) return { made: part('div', 'empty') };
  const picture = part('canvas', 'wave');
  const state = part('small', 'state');
  const line = part('i', 'line');
  const made = button('clip', [picture, part('span', 'name', name), state, line]);
  made.dataset.track = track;
  made.onclick = () => pressClip(track, scene);
  return { made, picture, state, line, name: `${nameOf(track, -1)}, ${nameOf(-1, scene)}: ${name}` };
}

const cells = Array.from({ length: SCENES }, (_, scene) => Array.from({ length: TRACKS }, (_, track) => makeCell(track, scene)));
const rows = cells.map((_, scene) => {
  const name = nameOf(-1, scene);
  const made = button('scene', [part('span', '', name)]);
  made.ariaLabel = `All of ${name}`;
  made.onclick = () => pressScene(scene);
  return made;
});
$('grid').append(part('span', 'corner'), ...tracks.map((_, track) => part('h2', '', nameOf(track, -1))),
  ...cells.flatMap((row, scene) => [rows[scene], ...row.map(({ made }) => made)]));

function drawWaves() {
  cells.forEach((row, scene) => row.forEach(({ picture }, track) => {
    if (!picture) return;
    const ratio = window.devicePixelRatio || 1;
    const [width, height] = [picture.clientWidth, picture.clientHeight].map((size) => Math.round(size * ratio));
    if (!width || !height) return;
    Object.assign(picture, { width, height });
    const columns = Math.max(1, Math.floor(width / (3 * ratio)));
    const peaks = new Float32Array(desk.memory.buffer, desk.view(track, scene, columns), columns);
    const most = Math.max(...peaks, 1e-6);
    const pen = picture.getContext('2d');
    pen.fillStyle = getComputedStyle(picture).color;
    peaks.forEach((peak, n) => {
      const tall = Math.max(ratio, (peak / most) * height);
      pen.fillRect(n * 3 * ratio, (height - tall) / 2, 2 * ratio, tall);
    });
  }));
}

function showCell(track, scene) {
  const { made, state, name } = cells[scene][track];
  if (!state) return;
  const { plays, waits, at } = tracks[track];
  const ends = plays === scene && waits !== undefined;
  const comes = waits === scene;
  const beats = `in ${left(at)}`;
  made.classList.toggle('plays', plays === scene);
  made.classList.toggle('waits', comes);
  made.classList.toggle('ends', ends);
  made.ariaPressed = plays === scene || comes;
  state.textContent = comes ? beats : ends ? `ends ${beats}` : '';
  const does = comes ? 'begins on the next bar' : ends ? 'ends on the next bar' : plays === scene ? 'plays' : '';
  made.ariaLabel = does ? `${name}, ${does}` : name;
}
const showTrack = (track) => { for (let scene = 0; scene < SCENES; scene++) showCell(track, scene); };

// ───────────────────────── what is heard ─────────────────────────

let beat = { number: -1, at: 0 }; // the last one that was heard, and the engine's frame it was on
let now = 0; // the engine's frame that was heard last
let ahead = 0; // how far the context's frames are ahead of the engine's
let asked = 0; // presses that have not been heard yet

// How many beats there are up to a frame of the engine, from what is heard now.
const left = (at) => Math.max(1, Math.ceil(((at - now) * tempo) / (60 * contextNow()) - 0.01));
const contextNow = () => context?.sampleRate ?? 48000;

// The shared part calls this for each report of the engine, when it is heard. Without a report the sound is gone.
function light(step, report) {
  if (!report) {
    told = undefined;
    asked = 0;
    desk.note_rest(now);
  } else {
    now = report.at;
    ahead = report.frame - report.at;
  }
  if (step < 0) {
    if (report) desk.note_rest(report.at);
    for (const track of tracks) track.plays = track.waits = undefined;
    tracks.forEach((_, track) => showTrack(track));
    showLines();
    beat = { number: -1, at: 0 };
    showBeat();
    // A press that is still on its way begins the next one.
    if (!asked) setPlaying(false);
    return;
  }
  const { what, track, scene, number } = report;
  const it = tracks[track];
  if (what === TOOK || what === NOTHING) asked = Math.max(0, asked - 1);
  if (what === TOOK) {
    desk.note(report.at, number, track, scene);
  } else if (what === WAITS) Object.assign(it, { waits: scene, at: number });
  else if (what === LEFT) it.waits = undefined;
  else if (what === BEGAN || what === ROUND) {
    if (what === BEGAN) Object.assign(it, { plays: scene, waits: undefined });
    showLine(track, scene, number);
  } else if (what === ENDED) {
    Object.assign(it, { plays: undefined, waits: undefined });
    showLines();
  } else if (what === BEAT) {
    beat = { number, at: report.at };
    showBeat();
    tracks.forEach(({ waits }, n) => { if (waits !== undefined) showTrack(n); });
  }
  if (it) showTrack(track);
}

function showBeat() {
  [...$('beats').children].forEach((dot, n) => dot.classList.toggle('lit', beat.number >= 0 && n === beat.number % BEATS));
}

// The line that runs over a clip while a round of it is heard.
function showLine(track, scene, frames) {
  showLines();
  cells[scene][track].line.animate([{ transform: 'scaleX(0)' }, { transform: 'scaleX(1)' }], { duration: (1000 * frames) / contextNow() });
}
function showLines() {
  tracks.forEach(({ plays }, track) => cells.forEach((row, scene) => {
    if (plays !== scene) row[track].line?.getAnimations().forEach((one) => one.cancel());
  }));
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine makes the loops for a tempo when it is told of it, once.
let told;
const first = () => (told === tempo ? [] : [{ tempo: (told = tempo) }]);
const level = () => ($('volume').value / 100) ** 2;

let known; // the sample rate and the tempo that the page's own loops were made for
function matchDesk() {
  const wanted = `${contextNow()} ${tempo}`;
  if (known !== wanted) desk.set_up(contextNow(), tempo);
  known = wanted;
}

let retuning; // a promise, while the engine gets another tempo
let stops = 0;
async function press(kind, track = 0, scene = 0) {
  const tuned = retuning;
  if (kind === HALT) {
    setPlaying(false);
    // Nothing may be heard after Stop: a press that has not reached the engine yet never will.
    stops += 1;
    if (!live || tuned) return;
  }
  const before = stops;
  asked += 1;
  if (kind !== HALT && !playing) {
    setPlaying(true);
    requestAnimationFrame(follow);
  }
  say('');
  const opened = open(); // inside the press, which is when a phone allows it
  try { await opened; } catch { return; } // the shared part has said why
  await tuned;
  if (!live) return;
  if (stops !== before) {
    asked = Math.max(0, asked - 1);
    return;
  }
  matchDesk();
  send({ press: [kind, track, scene] });
}

let row = 0; // the scene that Play begins with
function pressScene(scene) {
  row = scene;
  press(SCENE, 0, scene);
}
function pressClip(track, scene) {
  const { plays, waits } = tracks[track];
  if (waits === scene || (waits === -1 && plays === scene)) press(LEAVE, track);
  else if (plays === scene && waits === undefined) press(STOP, track);
  else press(CLIP, track, scene);
}
function pressPlay() {
  if (playing) press(HALT);
  else pressScene(row);
}

// Another tempo is another set of loops. Making them takes longer than a block of sound lasts, so it is silent first.
async function retune() {
  const wanted = Number($('tempo').value);
  if (wanted === tempo) return;
  const played = playing;
  if (played) press(HALT);
  retuning = (async () => {
    for (let wait = 0; wait < 100 && (asked || lit >= 0); wait++) await sleepFor(20);
    tempo = wanted;
    matchDesk();
    if (live) first().forEach((message) => live.node.port.postMessage(message));
    if (played) say(`The loops are now made for ${tempo} beats a minute.`);
  })();
  await retuning;
  retuning = undefined;
}
const sleepFor = (ms) => new Promise((done) => setTimeout(done, ms));

// ───────────────────────── saving ─────────────────────────

const heardUpTo = () => (playing && live ? Math.max(0, heardFrame(live) - ahead) : now);

async function wavFile(bits) {
  if (!desk.save(heardUpTo(), bits)) throw new Error(written());
  const parts = [];
  let since = performance.now();
  do {
    parts.push(new Uint8Array(desk.memory.buffer, desk.saved(), desk.saved_bytes()).slice());
    if (performance.now() - since > 12) { await sleepFor(0); since = performance.now(); }
  } while (desk.save_piece());
  return new Blob(parts, { type: 'audio/wav' });
}

let saving = false;
async function save() {
  if (saving) return;
  saving = true;
  try {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(await wavFile(24));
    link.download = 'clips.wav';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    say(`Saved what you played as ${link.download}`);
  } catch (error) {
    say(`Not saved: ${error.message}`);
  } finally {
    saving = false;
  }
}

// ───────────────────────── hands ─────────────────────────

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
  $('end').disabled = !playing;
}
let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

$('play').onclick = pressPlay;
$('end').onclick = () => press(STOP_ALL);
$('save').onclick = save;

document.addEventListener('keydown', (event) => {
  if (event.altKey || event.ctrlKey || event.metaKey || event.repeat) return;
  if (event.key === ' ') pressPlay();
  else if (event.key >= '1' && event.key <= String(SCENES) && event.key.length === 1) pressScene(event.key - 1);
});
// Space is for the whole page, so it must not press the button that has the focus as well. Enter still does.
for (const kind of ['keydown', 'keyup']) document.addEventListener(kind, (event) => { if (event.key === ' ') event.preventDefault(); });

bindSlider($('tempo'), $('tempoText'), { unit: 'bpm', home: 112, onInput: () => {} });
$('tempo').addEventListener('change', retune);
$('tempo').addEventListener('pointerup', () => setTimeout(retune)); // a double press puts it back without a change event
bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel });

tracks.forEach((_, track) => showTrack(track));
showPlaying();
new ResizeObserver(drawWaves).observe($('grid'));
