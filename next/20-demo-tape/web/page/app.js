// ───────────────────────── the tape ─────────────────────────

// The engine's module is used twice: by the browser's audio thread, which plays and records, and here, where it writes the WAV,
// which would stop the sound there. The takes are kept by this page, and both get a copy of each.
engineInputs = 1; // for the shared part: this engine records
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;
const words = (of) => {
  const length = desk[of]();
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), length));
};
let deskRate = 48000;
desk.start(deskRate);
const ABOUT = JSON.parse(words('about'));
const BEATS = ABOUT.bars * ABOUT.beats;
const NAMES = 'ABC';
const COLUMNS = 900; // how finely a wave is drawn

// What Undo goes back to. A take is { samples, peaks, level, pan, shift }, `shift` in milliseconds, and nobody changes one that is
// there: a change makes another object with the same samples.
let tape = { tempo: ABOUT.tempo[2], takes: Array(ABOUT.takes).fill(null), chosen: -1, beat: ABOUT.beat[2] };

const mixOf = ({ takes, chosen, beat }) => [takes[chosen] ? chosen : -1, takes[chosen]?.level ?? 0, takes[chosen]?.pan ?? 0, beat];
const sameSound = (a, b) => a?.samples === b?.samples && a?.shift === b?.shift;

// How many frames later a take is heard than it was recorded. The engine moves its own copy, so that a note which rings across the
// new beginning or end does not click there.
const later = ({ shift }) => Math.round((shift * deskRate) / 1000);
// A take for the audio thread, in pieces, because it copies them between two callbacks.
function* pieces(slot, take) {
  const { samples } = take;
  for (let at = 0; at < samples.length; at += 8192) {
    yield { take: slot, frames: samples.length, at, piece: samples.slice(at, at + 8192), last: at + 8192 >= samples.length, later: later(take) };
  }
}
function toDesk(slot, take) {
  if (!take) return desk.take_clear(slot);
  const room = desk.take_room(slot, take.samples.length);
  if (room) new Float32Array(desk.memory.buffer, room, take.samples.length).set(take.samples);
  return room && desk.take_set_at(slot, later(take));
}

// Put `next` in the place of what is there, here and on the audio thread. The order matters: another tempo needs an empty tape.
const post = (message) => live?.node.port.postMessage(message);
function change(next) {
  const was = tape;
  tape = next;
  const other = tape.takes.map((take, slot) => !sameSound(take, was.takes[slot]));
  other.forEach((is, slot) => { if (is && was.takes[slot]) { desk.take_clear(slot); post({ clear: slot }); } });
  if (tape.tempo !== was.tempo) {
    desk.tempo(tape.tempo);
    if (!before) post({ tempo: tape.tempo });
  }
  other.forEach((is, slot) => {
    if (!is || !tape.takes[slot]) return;
    toDesk(slot, tape.takes[slot]);
    for (const piece of pieces(slot, tape.takes[slot])) post(piece);
  });
  desk.mix(...mixOf(tape));
  tell(() => ({ mix: mixOf(tape) }));
  show();
}
const withTake = (slot, take) => ({ ...tape, takes: tape.takes.map((old, n) => (n === slot ? take : old)) });
const withChosen = (more) => withTake(tape.chosen, { ...tape.takes[tape.chosen], ...more });

// ───────── Undo ─────────

let past = []; // { tape, name }: what was there before each step, and what the step was
let future = [];
let before; // as it was when a hand began a change: that change is one step

function step(name, was = before) {
  before = undefined;
  if (!was || was === tape) return;
  // The beat begins anew at another tempo, so it does that once, when the hand lets go.
  if (was.tempo !== tape.tempo) post({ tempo: tape.tempo });
  past.push({ tape: was, name });
  if (past.length > 50) past.shift();
  future = [];
  showButtons();
}
function history(from, to, done) {
  if (recording || !from.length) return;
  const last = from.pop();
  to.push({ tape, name: last.name });
  change(last.tape);
  say(`${last.name}: ${done}.`);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for.
const first = () => [{ tempo: tape.tempo }, ...tape.takes.flatMap((take, slot) => (take ? [...pieces(slot, take)] : [])), { mix: mixOf(tape) }];
const level = () => 1;

// The desk writes at the rate the audio thread runs at. Once there is a take, a new context has to take the take's rate.
function matchRate({ context: { sampleRate } }) {
  contextRate = sampleRate;
  if (deskRate === sampleRate) return;
  deskRate = sampleRate;
  desk.start(deskRate);
  desk.tempo(tape.tempo);
  tape.takes.forEach((take, slot) => { if (take) toDesk(slot, take); });
  desk.mix(...mixOf(tape));
}

const press = () => (recording ? halt() : toggle());

let place = null; // of the loop that is heard, from 0 to 1
// The shared part calls this when a report of the engine is heard. -1 says that it stopped, and without a report that the browser
// took the sound away: a take that was being recorded is kept as far as it came.
function light(at, report) {
  if (recording?.asked && report?.run === recording.run) {
    takeIn(report);
    if (report.state === 1) startSource(report.downbeat);
    if (recording.got === recording.samples.length || at < 0) finish(report.lost);
  } else if (recording && !report) finish(0);
  place = at < 0 || !report || report.state === 1 ? null : report.place;
  showHead(report);
}

// ───────────────────────── recording ─────────────────────────

let source = 'melody'; // or 'file' or 'microphone'
let file; // { name, data }
let recording; // { slot, run, samples, got, peaks, over }
let runs = 0; // recordings so far. A report says which one it is of: that of an earlier Stop may still be on its way

async function record() {
  if (recording && !recording.ends) return halt();
  if (recording) await recording.over; // Stop and Record right after it: what was stopped is put away first
  if (recording) return;
  const slot = tape.takes.indexOf(null);
  if (slot < 0) return say('All three takes are there. Delete one to record another.');
  if (source === 'file' && !file) return $('chooser').click();
  let end;
  const mine = recording = { slot, run: runs += 1, got: 0, peaks: new Float32Array(2 * COLUMNS), from: source };
  mine.over = new Promise((done) => { end = done; });
  mine.end = end;
  say('');
  setPlaying(true);
  show();
  // iPhones let a page record only if it says so, and before the sound begins.
  if (navigator.audioSession) navigator.audioSession.type = source === 'microphone' ? 'play-and-record' : 'playback';
  const opened = open(); // still inside the press, which is when a browser allows sound
  let late = 0;
  try {
    if (source === 'microphone') {
      mine.stream = await microphone();
      mine.stream.getAudioTracks().forEach((track) => track.addEventListener('ended', () => wentAway(mine)));
      late = lateOf(await opened, mine.stream);
    }
    const running = await opened;
    matchRate(running);
    if (source === 'file') mine.sound = await decoded(running.context);
  } catch (error) {
    if (recording === mine) drop(error.words ?? `Nothing is recorded: ${error.message}`);
    return;
  }
  if (recording !== mine || mine.ends) { // Stop came first
    mine.stream?.getTracks().forEach((track) => track.stop());
    return;
  }
  mine.samples = new Float32Array(desk.frames());
  if (mine.stream) {
    mine.node = new MediaStreamAudioSourceNode(live.context, { mediaStream: mine.stream });
    mine.node.connect(live.node);
  }
  mine.asked = true;
  // Chosen already, so it is heard from the moment it is complete.
  send({ mix: [slot, ABOUT.level[2], ABOUT.pan[2], tape.beat] });
  send({ record: [slot, late], run: mine.run });
  requestAnimationFrame(follow);
}

const REFUSED = {
  NotAllowedError: 'The microphone was not allowed. The melody or a file can be the take.',
  NotFoundError: 'There is no microphone here. The melody or a file can be the take.',
  NotReadableError: 'Another app has the microphone. Close it, or take the melody or a file.',
};
async function microphone() {
  try {
    // As it is: what makes a call clearer takes the music away.
    return await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: false, noiseSuppression: false, autoGainControl: false } });
  } catch (error) {
    throw Object.assign(new Error(error.message), { words: REFUSED[error.name] ?? `There is no microphone: ${error.message || error.name}` });
  }
}
// How much later than the beat a microphone's sound arrives: the way to the loudspeaker, and the way in, as far as the browser says.
const lateOf = ({ context }, stream) => Math.round(context.sampleRate * ((context.outputLatency || context.baseLatency || 0) + (stream.getAudioTracks()[0].getSettings().latency || 0)));

async function decoded(context) {
  let sound;
  try {
    sound = await context.decodeAudioData(file.data.slice(0));
  } catch {
    throw Object.assign(new Error(), { words: `${file.name} is no sound that this browser can read.` });
  }
  const one = new Float32Array(desk.frames());
  for (let channel = 0; channel < sound.numberOfChannels; channel++) {
    const from = sound.getChannelData(channel);
    for (let i = 0; i < Math.min(one.length, from.length); i++) one[i] += from[i] / sound.numberOfChannels;
  }
  return one;
}

function theMelody() {
  const length = desk.melody(); // makes it, so this comes first: only then is there a place to read
  return new Float32Array(desk.memory.buffer, desk.melody_samples(), length).slice();
}

// The melody and a file are played into the engine from the downbeat on, to the frame, and are heard as well.
function startSource(downbeat) {
  const mine = recording;
  if (mine.node) return;
  const samples = mine.sound ?? theMelody();
  const { context, node, volume } = live;
  const buffer = new AudioBuffer({ length: samples.length, sampleRate: context.sampleRate });
  buffer.copyToChannel(samples, 0);
  mine.node = new AudioBufferSourceNode(context, { buffer });
  mine.node.connect(node);
  mine.node.connect(volume);
  // If the page was so busy that the beat has begun, what is left still comes in at its place.
  const soon = Math.ceil(context.currentTime * context.sampleRate) + 512;
  const from = soon > downbeat ? soon - downbeat : 0;
  mine.node.start((downbeat + from) / context.sampleRate, from / context.sampleRate);
}

function takeIn({ at, samples }) {
  const { samples: all, peaks } = recording;
  if (!samples?.length) return;
  all.set(samples, at);
  recording.got = at + samples.length;
  measure(peaks, samples, at, all.length);
}
// The lowest and the highest sample of each column.
function measure(peaks, samples, at, length) {
  for (let i = 0; i < samples.length; i++) {
    const column = 2 * Math.floor(((at + i) * COLUMNS) / length);
    peaks[column] = Math.min(peaks[column], samples[i]);
    peaks[column + 1] = Math.max(peaks[column + 1], samples[i]);
  }
}

function putAway() {
  const mine = recording;
  recording = undefined;
  mine.node?.disconnect();
  mine.node?.stop?.();
  mine.stream?.getTracks().forEach((track) => track.stop()); // and the browser's sign that somebody listens goes out
  mine.end();
  return mine;
}
function drop(why) {
  putAway();
  setPlaying(false);
  if (live) send({ play: false });
  say(why);
  show();
}
function finish(lost) {
  const { slot, samples, got, peaks, away } = putAway();
  if (!got) {
    say(away ? NO_TAKE.away : NO_TAKE.stopped);
    return show();
  }
  const was = tape;
  const take = { samples, peaks, level: ABOUT.level[2], pan: ABOUT.pan[2], shift: 0 };
  tape = { ...withTake(slot, take), chosen: slot };
  toDesk(slot, take); // The audio thread has it already.
  desk.mix(...mixOf(tape));
  tell(() => ({ mix: mixOf(tape) }));
  step(`Take ${NAMES[slot]}`, was);
  const ms = Math.ceil((lost * 1000) / deskRate);
  const there = away ? `The microphone went away. Take ${NAMES[slot]} has what came before.` : `Take ${NAMES[slot]} is there.`;
  say(lost ? `${there} ${ms} ms did not arrive and are silent in it.` : away ? there : `${there} Record another, or save the mix.`);
  show();
}
const NO_TAKE = { stopped: 'Stopped before the first beat, so there is no take.', away: 'The microphone went away before the first beat, so there is no take.' };
function halt() {
  setPlaying(false);
  if (recording) {
    // Not yet with the engine: there is nothing to wait for.
    if (!recording.asked) return drop(recording.away ? NO_TAKE.away : NO_TAKE.stopped);
    recording.ends = true;
  }
  if (live) send({ play: false });
}
// The microphone is pulled out, or the browser takes its permission back, in the middle of a take. Without this the take would go on
// with silence and be called complete. It ends there like a Stop, and what arrived is kept.
function wentAway(mine) {
  if (recording !== mine || mine.ends) return;
  mine.away = true;
  halt();
}

// ───────────────────────── showing ─────────────────────────

const lanes = tape.takes.map((_, slot) => {
  const lane = document.importNode($('lane').content, true).firstElementChild;
  const [choose, canvas, out] = lane.children;
  choose.textContent = NAMES[slot];
  choose.ariaLabel = `Take ${NAMES[slot]}`;
  out.ariaLabel = `Delete take ${NAMES[slot]}`;
  const pick = () => {
    if (recording || !tape.takes[slot]) return;
    change({ ...tape, chosen: tape.chosen === slot ? -1 : slot });
  };
  choose.onclick = pick;
  canvas.onclick = pick;
  out.onclick = () => {
    const was = tape;
    change({ ...withTake(slot, null), chosen: tape.chosen === slot ? tape.takes.findIndex((take, n) => take && n !== slot) : tape.chosen });
    step(`Take ${NAMES[slot]} deleted`, was);
    say(`Take ${NAMES[slot]} is deleted. Undo brings it back.`);
  };
  $('lanes').append(lane);
  return { lane, choose, canvas, out };
});
new ResizeObserver(() => lanes.forEach((_, slot) => draw(slot))).observe($('lanes'));

function draw(slot) {
  const { canvas } = lanes[slot];
  const dense = devicePixelRatio || 1;
  const [wide, high] = [canvas.clientWidth, canvas.clientHeight];
  if (!wide) return;
  if (canvas.width !== Math.round(wide * dense)) canvas.width = Math.round(wide * dense);
  if (canvas.height !== Math.round(high * dense)) canvas.height = Math.round(high * dense);
  const pen = canvas.getContext('2d');
  pen.setTransform(dense, 0, 0, dense, 0, 0);
  pen.clearRect(0, 0, wide, high);
  for (let beat = 1; beat < BEATS; beat++) {
    pen.fillStyle = beat % ABOUT.beats ? '#ffffff0a' : '#ffffff24';
    pen.fillRect(Math.round((beat * wide) / BEATS), 0, 1, high);
  }
  const { peaks, shift = 0 } = tape.takes[slot] ?? (recording?.slot === slot ? recording : {});
  if (!peaks) return;
  pen.fillStyle = getComputedStyle(canvas).color;
  const by = (shift * deskRate * COLUMNS) / 1000 / desk.frames();
  for (let column = 0; column < COLUMNS; column++) {
    const [low, top] = [peaks[2 * column], peaks[2 * column + 1]].map((x) => Math.sign(x) * Math.min(1, Math.sqrt(Math.abs(x))));
    pen.fillRect(((column + by) * wide) / COLUMNS, high / 2 - (top * high) / 2 - 0.5, Math.max(1, wide / COLUMNS), ((top - low) * high) / 2 + 1);
  }
}

function show() {
  const chosen = tape.takes[tape.chosen];
  lanes.forEach(({ lane, choose, out }, slot) => {
    const there = Boolean(tape.takes[slot]);
    lane.classList.toggle('there', there);
    lane.classList.toggle('chosen', there && slot === tape.chosen);
    lane.classList.toggle('records', recording?.slot === slot);
    choose.ariaPressed = there && slot === tape.chosen;
    choose.disabled = !there || Boolean(recording);
    out.disabled = !there || Boolean(recording);
    draw(slot);
  });
  tempo.show(tape.tempo);
  beat.show(tape.beat);
  sliders.forEach(([name, slider]) => {
    slider.show(chosen?.[name] ?? 0);
    $(name).disabled = !chosen;
  });
  const full = tape.takes.some(Boolean);
  $('tempo').disabled = full || Boolean(recording);
  $('tempo').title = full ? 'The takes fit this tempo only' : '';
  $('record').ariaPressed = Boolean(recording);
  $('record').ariaLabel = recording ? 'Stop recording' : 'Record';
  for (const button of $('sources').querySelectorAll('button')) {
    button.ariaPressed = button.dataset.source === source;
    button.disabled = Boolean(recording);
  }
  $('sourceText').textContent = { melody: 'A melody of ours plays as if it were you.', file: file ? file.name : '', microphone: 'Wear headphones, or it hears the beat as well.' }[source];
  showButtons();
}
function showButtons() {
  for (const [id, steps] of [['undo', past], ['redo', future]]) {
    $(id).disabled = !steps.length || Boolean(recording);
    $(id).title = steps.at(-1)?.name ?? '';
  }
  $('save').disabled = Boolean(recording);
}
function showHead(report) {
  const counts = recording && report?.state === 1;
  $('head').hidden = place === null;
  if (place !== null) $('head').style.setProperty('--at', place);
  $('count').textContent = counts ? report.beat + 1 : '';
  $('input').hidden = !recording || counts; // Nothing is taken in before the first beat.
  if (recording && report) {
    meter.show([{ peak: report.peak, rms: report.peak * 0.7 }]);
    draw(recording.slot);
  }
}
function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 8000);
}

// ───────────────────────── the controls ─────────────────────────

const meter = Glyphwork.bindMeter($('meter'));
const slide = (id, [min, max, home], name, unit, format, onInput, by = 1) => {
  Object.assign($(id), { min, max, step: by, value: home });
  return Glyphwork.bindSlider($(id), $(`${id}Text`), { unit, format, home, onInput: (value) => { before ??= tape; change(onInput(value)); }, onEnd: () => step(name) });
};
const loudness = (value) => (value <= ABOUT.level[0] ? 'off' : value.toFixed(1));
const signed = (value) => (value ? `${value > 0 ? '+' : '−'}${Math.abs(value)}` : '0');
const tempo = slide('tempo', ABOUT.tempo, 'Tempo', 'bpm', String, (value) => ({ ...tape, tempo: value }));
const beat = slide('beat', ABOUT.beat, 'Beat', 'dB', loudness, (value) => ({ ...tape, beat: value }), 0.5);
const sliders = [
  ['level', slide('level', ABOUT.level, 'Take, level', 'dB', loudness, (value) => withChosen({ level: value }), 0.5)],
  ['pan', slide('pan', ABOUT.pan, 'Take, pan', '', (value) => (Math.abs(value) < 0.005 ? 'middle' : `${Math.round(100 * Math.abs(value))} ${value < 0 ? 'left' : 'right'}`), (value) => withChosen({ pan: value }), 0.05)],
  ['shift', slide('shift', [-150, 150, 0], 'Take, earlier or later', 'ms', signed, (value) => withChosen({ shift: value }))],
];

$('play').onclick = press;
$('record').onclick = record;
$('undo').onclick = () => history(past, future, 'taken back');
$('redo').onclick = () => history(future, past, 'done again');
for (const button of $('sources').querySelectorAll('button')) {
  button.onclick = () => {
    source = button.dataset.source;
    if (source === 'file') $('chooser').click();
    show();
  };
}
$('chooser').onchange = async () => {
  const [one] = $('chooser').files;
  $('chooser').value = '';
  if (!one) return;
  file = { name: one.name, data: await one.arrayBuffer() };
  source = 'file';
  say(`${one.name} is ready. Press Record.`);
  show();
};

function wavFile(bits) {
  const size = desk.save(bits);
  if (!size) throw new Error(words('refusal'));
  return new Blob([new Uint8Array(desk.memory.buffer, desk.saved(), size)], { type: 'audio/wav' });
}
$('save').onclick = () => {
  try {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(wavFile(24));
    link.download = 'demo-tape.wav';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    say(`Saved the mix as ${link.download}`);
  } catch (error) {
    say(`Not saved: ${error.message}`);
  }
};

// Takes are only in this page.
window.addEventListener('beforeunload', (event) => { if (tape.takes.some(Boolean)) event.preventDefault(); });

document.addEventListener('keydown', (event) => {
  const { key, target } = event;
  const control = event.ctrlKey || event.metaKey;
  if (control && !event.altKey && ['z', 'y'].includes(key.toLowerCase())) {
    event.preventDefault();
    $(key.toLowerCase() === 'y' || event.shiftKey ? 'redo' : 'undo').click();
  } else if (control || event.altKey || target.tagName === 'SUMMARY') {
    // The browser's own.
  } else if (key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat) press();
  } else if (!event.repeat && key.toLowerCase() === 'r') record();
  else if (NAMES.includes(key.toUpperCase()) && key.length === 1) lanes[NAMES.indexOf(key.toUpperCase())].choose.click();
});
// Space presses a button when it is let go.
document.addEventListener('keyup', (event) => { if (event.key === ' ' && event.target.tagName === 'BUTTON') event.preventDefault(); });

desk.mix(...mixOf(tape));
show();
showPlaying();
