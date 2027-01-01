// ───────────────────────── the song ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to read files and look at them.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const breathe = () => new Promise((done) => setTimeout(done));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const MOST_BYTES = 2 ** 30; // as the terminal version: 20 minutes of stereo at 96 kHz as floats fit

let name = '';
let frames = 0;
let rate = 48000;
let busy = false; // a file is being read

let part = [0, 0]; // what repeats. Two equal frames are none
let close = false; // whether only the part is shown
let held; // the part and the view from before the hand that drags across the wave
let speed = 70; // in percent
let pitch = 0; // in semitones
let training = false; // faster after each round

async function openBytes(title, put) {
  if (busy) return false;
  busy = true;
  say(`Reading ${title}`);
  try {
    await put();
    if (!desk.open_file()) throw new Error(deskText());
    halt();
    for (let since = performance.now(); desk.read_piece();) {
      if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
    }
  } catch (error) {
    say(`Not opened: ${title}: ${error.message}.`);
    return false;
  } finally {
    busy = false;
  }
  [name, rate, frames] = [title, desk.rate(), desk.frames()];
  // A new song gets a new engine, at the song's own sample rate. Then the old one's memory is free again.
  if (live) letGo();
  contextRate = rate;
  place = { at: 0, frame: 0, speed: speed / 100, round: 0 };
  close = false;
  held = undefined;
  const song = { frames, step: 2 * rate, peaks: outline };
  wave.show(song);
  overview.show(song);
  choose(0, 0);
  say('');
  return true;
}

async function openFile(file) {
  if (!file) return false;
  return openBytes(file.name, async () => {
    const bytes = await fileBytes(file, MOST_BYTES);
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  });
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the song when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0, speed: 0.7, round: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let given; // the sound that has the song

const settings = () => ({
  speed: speed / 100,
  pitch,
  training: training ? [+$('step').value / 100, +$('goal').value / 100] : [0, 1],
  part,
});

function hand({ node: { port } }) {
  const [channels, most] = [desk.channels(), desk.piece_frames()];
  port.postMessage({ expect: [channels, frames] });
  // This many frames at a time, because the audio thread copies them between two callbacks.
  for (let at = 0; at < frames; at += most) {
    const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
      desk.memory.buffer, desk.sound_samples(channel) + 4 * at, Math.min(most, frames - at)).slice());
    port.postMessage({ piece }, piece.map((channel) => channel.buffer));
  }
  port.postMessage({ complete: true });
}

async function press() {
  if (busy || !frames) return;
  if (playing) return halt();
  setPlaying(true);
  const mine = presses;
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return; // The shared part has said why.
  }
  // Another press came while the sound began. The last one speaks to the engine.
  if (mine !== presses || live !== running) return;
  if (given !== running) {
    hand(running);
    given = running;
    send({ ...settings(), seek: Math.round(place.at) });
  }
  send({ play: true });
  requestAnimationFrame(follow);
}

function halt() {
  if (!playing) return;
  place = { ...place, at: here() };
  setPlaying(false);
  // Not by send(), which waits a moment: when another song is opened, the sound is let go of right after this.
  live?.node.port.postMessage({ play: false });
}

// The frame of the song that is heard now.
function here() {
  if (!moving || !live || !readings.length) return place.at;
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  // At the end of the part it turns back, and the report of that comes a picture later.
  const end = part[0] < part[1] && place.at < part[1] ? part[1] : frames;
  return Math.min(end, place.at + Math.max(0, heard - place.frame) * place.speed);
}

// The shared part calls this when a report of the engine is heard: from now on it is this place, at this speed.
function light(step, report) {
  if (!report) {
    moving = false;
    return;
  }
  place = report;
  moving = step > 0;
  if (report.ended) setPlaying(false);
  // The engine makes it faster by itself. The dial shows what is heard.
  if (training && moving && !dialling) showSpeed(Math.round(report.speed * 100));
  showRound();
  animate();
}

// Give a change to an engine that has the song. One that starts gets all of them at once.
const change = (message) => { if (live && given === live) send(message); };
// While a knob turns, one message for each picture is enough.
const turned = () => { if (live && given === live) tell(() => ({ speed: speed / 100, pitch })); };

function setSpeed(percent) {
  showSpeed(Math.min(Math.max(Math.round(percent), 50), 100));
  turned();
}

function setPitch(semitones) {
  pitch = semitones;
  turned();
}

function choose(a, b) {
  part = [Math.min(a, b), Math.max(a, b)].map((at) => Math.round(Math.min(Math.max(at, 0), frames)));
  // Shorter than a fiftieth of a second is no part.
  if (part[1] - part[0] < rate / 50) part = [0, 0];
  if (part[0] === part[1]) close = false;
  change({ part });
  showPart();
}

function seek(at) {
  at = Math.round(Math.min(Math.max(at, 0), frames - 1));
  if (part[0] < part[1] && (at < part[0] || at >= part[1])) at = part[0];
  if (live && given === live) send({ seek: at });
  if (!playing) place = { ...place, at };
  paint();
}

// ───────────────────────── a file ─────────────────────────

// What is made: the part, or the whole song, once. Without `Faster each time`, which needs more rounds than one.
// It is made here and not on the audio thread, so the sound goes on meanwhile.
const chosen = () => (part[0] < part[1] ? part : [0, frames]);
async function wavFile(bits) {
  if (!desk.save(...chosen(), speed / 100, pitch, bits)) throw new Error('the engine cannot play it');
  return wavInPieces(desk);
}

// A song's name without its ending, and what was done to it. A file's name can have no colon.
function fileName() {
  const seconds = (at) => (at / rate).toFixed(1);
  const some = part[0] < part[1] ? `, ${seconds(part[0])} to ${seconds(part[1])} s` : '';
  const moved = pitch ? `, ${pitch > 0 ? '+' : '-'}${Math.abs(pitch)} semitones` : '';
  return `${name.replace(/\.[^.]*$/, '')}${some}, ${speed} percent${moved}.wav`;
}

let making = false;
async function saveSound() {
  if (making || busy || !frames) return;
  making = true;
  const name = fileName();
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

// ───────────────────────── showing ─────────────────────────

const clock = (at, digits = 1) => {
  const seconds = Math.floor((at / rate) * 10 ** digits + 1e-6) / 10 ** digits;
  return `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0')}`;
};

// The frames in view: the song, or the part with a little on both sides.
function shown() {
  if (held) return held.view;
  if (!close) return [0, frames];
  const room = (part[1] - part[0]) * 0.15;
  return [Math.max(0, part[0] - room), Math.min(frames, part[1] + room)];
}

// The lowest and highest samples, as Glyphwork's view asks for them when it draws. The address first: asking for it can move
// the memory.
function outline(from, to, columns) {
  const at = desk.view(from, to, columns);
  return new Float32Array(desk.memory.buffer, at, 2 * columns);
}

function paint() {
  if (!frames) return;
  const at = here();
  const view = shown();
  wave.look(...view);
  wave.mark(part[0] < part[1] ? part : null);
  wave.playhead(at);
  if (close) {
    overview.mark(view);
    overview.playhead(at);
  }
  const now = clock(at);
  if ($('time').textContent !== now) $('time').textContent = now;
}

// Every picture while something moves.
let painting = false;
function animate() {
  if (painting) return;
  painting = true;
  requestAnimationFrame(function draw() {
    paint();
    painting = playing || moving;
    if (painting) requestAnimationFrame(draw);
  });
}

function showSpeed(percent) {
  speed = percent;
  dial.show(percent);
  for (const made of document.querySelectorAll('[data-speed]')) made.ariaPressed = +made.dataset.speed === percent;
}

function showPart() {
  const some = part[1] > part[0];
  $('name').textContent = name;
  $('length').textContent = `of ${clock(frames, 0)}`;
  $('part').textContent = some ? `${clock(part[0])} to ${clock(part[1])} repeats` : 'The whole song. Drag across a part to repeat it';
  $('whole').disabled = $('closer').disabled = !some;
  $('closer').ariaPressed = close;
  $('overview').hidden = !close;
  showRound();
  animate();
}

function showRound() {
  $('round').textContent = part[1] > part[0] && playing ? `Round ${place.round + 1}` : '';
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Pause' : 'Play';
  showRound();
  animate();
}

function showTraining() {
  $('training').ariaPressed = training;
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

const wave = Glyphwork.bindWaveform($('wave'), {
  seek,
  stretch(next) {
    held ??= { part, view: shown() };
    part = next ?? [0, 0];
    paint();
  },
  drop() {
    const { part: before } = held;
    held = undefined;
    choose(...part);
    // What was chosen is heard at once. If only an end of it was pulled, it goes on.
    const pulled = before[0] < before[1] && before.some((at, n) => at === part[n]);
    if (part[0] < part[1] && !pulled) seek(part[0]);
  },
  cancel() {
    ({ part } = held);
    held = undefined;
    paint();
  },
}, { label: 'The song. Drag to choose a part, press to go there', format: (at) => clock(at, 0) });
// Closer shows the part, and this one the whole song above it. It is only looked at.
const overview = Glyphwork.bindWaveform($('overview'), { seek }, { label: 'The whole song', format: (at) => clock(at, 0) });

let dialling = false; // whether the speed is being moved by hand
// The song's own speed and pitch are where a double press goes back to.
const dial = Glyphwork.bindKnob($('speed'), $('speedText'), {
  unit: '%', home: 100, onInput: (value) => { dialling = true; setSpeed(value); }, onEnd: () => { dialling = false; },
});
const signed = (value) => (value ? `${value > 0 ? '+' : '−'}${Math.abs(value)}` : '0');
Glyphwork.bindKnob($('pitch'), $('pitchText'), { unit: 'semitones', home: 0, format: signed, onInput: setPitch });
for (const made of document.querySelectorAll('[data-speed]')) made.onclick = () => setSpeed(+made.dataset.speed);

const beginHere = () => choose(here(), part[1] > here() ? part[1] : frames);
const endHere = () => choose(part[0] < here() ? part[0] : 0, here());
$('from').onclick = beginHere;
$('to').onclick = endHere;
$('whole').onclick = () => choose(0, 0);
$('closer').onclick = () => { close = !close; showPart(); };
function train() {
  change({ training: settings().training });
  showTraining();
}
$('training').onclick = () => {
  training = !training;
  if (training && part[0] === part[1]) say('Choose a part first: it gets faster each time the part begins again.');
  train();
};
$('step').onchange = $('goal').onchange = train;

const KEYS = {
  ' ': press,
  ArrowUp: () => setSpeed(speed + 5),
  ArrowDown: () => setSpeed(speed - 5),
  ArrowLeft: () => seek(here() - 2 * rate),
  ArrowRight: () => seek(here() + 2 * rate),
  '[': beginHere,
  ']': endHere,
  Escape: () => choose(0, 0),
};
function typed(event) {
  if (event.altKey || event.ctrlKey || event.metaKey || !Object.hasOwn(KEYS, event.key)) return;
  // A field keeps its own keys, except Space, which means nothing to a slider.
  if (event.target.matches('select') || (event.target.matches('input') && event.key !== ' ')) return;
  event.preventDefault();
  if (event.type === 'keydown' && frames && !(event.repeat && event.key === ' ')) KEYS[event.key]();
}

$('play').onclick = press;
$('save').onclick = saveSound;
Glyphwork.bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel }).show(80);
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
// Files can be dragged onto the page. The shared part shows #drop meanwhile, and lets words and links be.
dropFiles(([file]) => openFile(file));

showSpeed(speed);
showTraining();
// Something to practise at once. It is made here, by the same module.
const demo = openBytes('Demo solo.wav', async () => desk.demo_file())
  .then(() => say('Press Play. Drag across a few notes, and they repeat.'));
