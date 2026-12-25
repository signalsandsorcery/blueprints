// ───────────────────────── the desk ─────────────────────────

// The engine's module runs twice. On the browser's audio thread it plays, and says where a key that was played lies.
// Here it is the desk: it keeps the notes as they were played, works out the notes that sound from them, and has Undo.
// This script shows what the desk says and has no notes of its own.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const PPQ = desk.ppq(); // ticks in a quarter note
const BEATS = desk.beats(); // quarter notes in the round
const ROUND = PPQ * BEATS;
const KEYS = { low: 48, high: 84 }; // three octaves around middle C
// The lines a note can be moved to: the note between two of them, and 1 for triplets.
const LINES = [[4, 0, '1/4'], [8, 0, '1/8'], [16, 0, '1/16'], [32, 0, '1/32'], [8, 1, '1/8 T'], [16, 1, '1/16 T']];

// What is not the desk's: the tempo, the beat, and how late this person's keys are.
const mine = { tempo: 100, beat: true, offset: 0 };
const shown = {}; // what was drawn and saved last, for whoever wants to look

// The desk writes a list and says how many notes it has. Each is five numbers: the note's number, where it begins and how
// long it is in ticks, its key, and how hard it was struck. They are taken out of its memory at once: a later call may move it.
function listOf(which) {
  const count = desk[which]();
  return Float64Array.from(new Float64Array(desk.memory.buffer, desk.numbers(), 5 * count));
}

// All that the engine plays: one message, every time. Its worklet gives on what is different.
const all = () => ({ set: { tempo: mine.tempo, beat: mine.beat, notes: listOf('sounding') } });

// ───────────────────────── the controls ─────────────────────────

const { bindSlider, bindKeyboard } = Glyphwork;

// bindSlider(input, output, { unit, format, onInput }) gives { show(value) }.
const slider = (id, unit, onInput) => bindSlider($(id), $(`${id}Text`), { unit, format: (value) => String(Math.round(value)), onInput });

const sliders = {
  tempo: slider('tempo', 'bpm', (value) => {
    mine.tempo = Math.round(value);
    changed();
  }),
  volume: slider('volume', '%', setLevel),
  tighten: slider('tighten', '%', (value) => {
    desk.tighten(Math.round(10 * value));
    changed();
  }),
  swing: slider('swing', '%', (value) => {
    desk.lines(desk.lines_now(), desk.triplets_now() ? 1 : 0, Math.round(10 * value));
    changed();
  }),
  offset: slider('offset', 'ms', (value) => setOffset(value)),
};

for (const [note, triplets, name] of LINES) {
  const button = document.createElement('button');
  button.textContent = name;
  button.onclick = () => {
    desk.lines(note, triplets, desk.swing_now());
    changed();
  };
  $('lines').append(button);
}
for (const button of $('ends').querySelectorAll('button')) {
  button.onclick = () => {
    desk.ends(Number(button.dataset.end));
    changed();
  };
}

$('beat').onclick = () => {
  mine.beat = !mine.beat;
  changed();
};
$('undo').onclick = () => (desk.undo() ? changed() : say('There is nothing to take back.'));
$('redo').onclick = () => (desk.redo() ? changed() : say('There is nothing to do again.'));
$('clear').onclick = () => {
  desk.clear();
  changed();
};

$('save').onclick = () => {
  const length = desk.save_file(mine.tempo);
  if (!length) return say('There are no notes to save yet.');
  shown.file = new Uint8Array(desk.memory.buffer, desk.file(), length).slice();
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([shown.file], { type: 'audio/midi' }));
  link.download = 'play-it-in.mid';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60000);
  return say(`Saved the notes that sound as ${link.download}`);
};

// Something at the desk is different: show it, and tell the engine.
function changed() {
  show();
  tell(all);
}

// Everything the page shows, from the desk. Undo can move every control.
function show() {
  const [played, sounding] = [listOf('played_list'), listOf('sounding')];
  Object.assign(shown, { played, sounding });
  sliders.tempo.show(mine.tempo);
  sliders.tighten.show(desk.tighten_now() / 10);
  sliders.swing.show(desk.swing_now() / 10);
  sliders.offset.show(mine.offset);
  // The notes were played to this tempo.
  $('tempo').disabled = played.length > 0;
  $('tempo').parentElement.classList.toggle('idle', played.length > 0);
  $('tempo').title = played.length ? 'The notes were played to this tempo. Clear them to choose another.' : '';
  // Swing moves the second of every two lines. Triplets have no such pair.
  $('swing').parentElement.classList.toggle('idle', desk.triplets_now());
  [...$('lines').querySelectorAll('button')].forEach((button, at) => {
    const [note, triplets] = LINES[at];
    button.ariaPressed = note === desk.lines_now() && Boolean(triplets) === Boolean(desk.triplets_now());
  });
  for (const button of $('ends').querySelectorAll('button')) button.ariaPressed = Boolean(Number(button.dataset.end)) === Boolean(desk.ends_now());
  $('beat').ariaPressed = mine.beat;
  const [were, are] = [played.length / 5, sounding.length / 5];
  const count = (n) => `${n} ${n === 1 ? 'note' : 'notes'}`;
  $('round').setAttribute('aria-label', were === 0 ? 'The four bars: no notes yet'
    : `The four bars: ${count(were)} played, ${are === were ? 'and all sound' : `${are} sound`}, tightened ${desk.tighten_now() / 10} %`);
  draw();
}

// ───────────────────────── the four bars ─────────────────────────

// The page draws them itself: the lines of the beats, a mark where each note was played, the notes that sound, and the
// playhead.
const canvas = $('round');
const pen = canvas.getContext('2d');
const tone = (name) => getComputedStyle(document.documentElement).getPropertyValue(name);

// Where the round is: the beat that was heard last, and the frame it began on. `undefined` while it does not go.
let head;
// The tick that is heard now, as far as the page can say.
function tickNow() {
  if (!head || !live) return undefined;
  const beat = (live.context.sampleRate * 60) / mine.tempo;
  const into = Math.min(1, Math.max(0, (heardFrame(live) - head.frame) / beat));
  return (head.beat + into) * PPQ;
}

function draw() {
  const { width, height } = canvas.getBoundingClientRect();
  const dots = window.devicePixelRatio || 1;
  if (canvas.width !== Math.round(width * dots) || canvas.height !== Math.round(height * dots)) {
    canvas.width = Math.round(width * dots);
    canvas.height = Math.round(height * dots);
  }
  pen.setTransform(dots, 0, 0, dots, 0, 0);
  pen.clearRect(0, 0, width, height);
  const x = (tick) => (tick / ROUND) * width;
  const rows = KEYS.high - KEYS.low + 1;
  const row = height / rows;
  // A key that the drawing has no row for is drawn in the nearest one.
  const y = (key) => (KEYS.high - Math.min(KEYS.high, Math.max(KEYS.low, key))) * row;
  for (let beat = 0; beat < BEATS; beat++) {
    pen.fillStyle = beat % 4 ? tone('--grid') : tone('--quiet');
    pen.fillRect(Math.round(x(beat * PPQ)), 0, 1, height);
  }
  const { played = [], sounding = [] } = shown;
  pen.fillStyle = tone('--lamp');
  for (let at = 0; at < sounding.length; at += 5) {
    const [, start, length, key] = sounding.subarray(at, at + 5);
    const tall = Math.max(3, row - 1);
    pen.fillRect(x(start), y(key), Math.max(2, x(Math.min(length, ROUND - start))), tall);
    // A note that goes on over the end of the four bars goes on at their beginning.
    if (start + length > ROUND) pen.fillRect(0, y(key), x(start + length - ROUND), tall);
  }
  // Where each was played: a thin mark, as high as two rows.
  pen.fillStyle = tone('--text');
  for (let at = 0; at < played.length; at += 5) pen.fillRect(x(played[at + 1]), y(played[at + 3]) - row / 2, 1, 2 * row);
  const tick = tickNow();
  if (tick !== undefined) {
    pen.fillStyle = tone('--text');
    pen.fillRect(x(tick % ROUND), 0, 2, height);
  }
}

// While the round goes the playhead moves with every picture.
function turn() {
  draw();
  if (head) requestAnimationFrame(turn);
}
new ResizeObserver(draw).observe(canvas);

// ───────────────────────── a hand against the clock ─────────────────────────

// A key's time is the time its event was made, not the time this script gets to it. Glyphwork's keyboard hands on the
// event with every key. Its time counts in milliseconds from the same moment as performance.now(): MDN Web Docs,
// https://developer.mozilla.org/en-US/docs/Web/API/Event/timeStamp
// When the keyboard lets its keys go by itself, as when the window is left, there is no event, and the time is now.

// What the browser says of the loudspeaker now: [the context's frame that is heard, the page's time in milliseconds]. The
// engine finds from such pairs which frame was heard as a key went down. sound.js reads the clock for the light in the
// same way, so a note lies where the playhead was.
function reading() {
  if (!live || live.context.state !== 'running') return undefined;
  const [at, now] = [clockReading(live), performance.now()];
  if (at === undefined) return undefined; // nothing is heard yet
  return [(at + now / 1000) * live.context.sampleRate, now];
}
// Ten times a second, and with every key. `tend` says that this message comes by the clock and not by a press.
setInterval(() => {
  const clock = reading();
  if (clock) live.node.port.postMessage({ tap: { clock }, tend: true });
}, 100);

let tapping = false; // tap along: keys are taps, and no note is written

function hand(tap, at = performance.now()) {
  send({ tap: { ...tap, at, clock: reading(), along: tapping } });
}
const down = (key, velocity, event) => hand({ key, velocity }, event?.timeStamp);
const up = (key, event) => hand({ key }, event?.timeStamp);

// What the engine says beside its beats. { played }: a note was played, which is where it begins and how long it is in
// ticks, its key, and how hard. { along }: a tap lay this many milliseconds after the beat.
function engineSays({ played, along }) {
  if (along !== undefined) tapped(along);
  else if (!played) return;
  else if (desk.played(...played)) changed();
  else say('That note was not taken: there are 1,024 already.');
}

const keyboard = bindKeyboard($('keyboard'), { ...KEYS, onDown: down, onUp: up });

// A MIDI keyboard, if the browser has one to give and the person says yes. Asked for only by this button. A key's time is
// its message's: MDN Web Docs, https://developer.mozilla.org/en-US/docs/Web/API/Web_MIDI_API
if (navigator.requestMIDIAccess) $('midi').hidden = false;
$('midi').onclick = async () => {
  try {
    const access = await navigator.requestMIDIAccess();
    const hear = () => {
      const names = [...access.inputs.values()].map((input) => {
        input.onmidimessage = fromMidi;
        return input.name;
      });
      $('midi').ariaPressed = names.length > 0;
      say(names.length ? `Playing from ${names.join(' and ')}.` : 'The browser has no MIDI keyboard to give. Plug one in.');
    };
    access.onstatechange = hear;
    hear();
  } catch (error) {
    say(`No MIDI keyboard: ${error.message}`);
  }
};
// Note On is 1001nnnn and Note Off is 1000nnnn, each with a key and a velocity (The MIDI Association, "Summary of MIDI 1.0
// Messages", https://midi.org/summary-of-midi-1-0-messages). Many keyboards send a release as a Note On with velocity 0.
function fromMidi({ data: [status, key, velocity], timeStamp }) {
  const kind = status & 0xf0;
  if (kind !== 0x90 && kind !== 0x80) return;
  const on = kind === 0x90 && velocity > 0;
  if (on) down(key, velocity, { timeStamp });
  else up(key, { timeStamp });
  if (key >= KEYS.low && key <= KEYS.high) keyboard.show(key, on);
}

// ───────────────────────── the offset, by hand ─────────────────────────

function setOffset(ms) {
  mine.offset = Math.round(Math.min(300, Math.max(-100, ms)));
  sliders.offset.show(mine.offset);
  if (live) live.node.port.postMessage({ tap: { offset: mine.offset } });
}

// Tap along: the next eight keys are taps on the beat. The desk says what they tell.
$('along').onclick = () => {
  tapping = !tapping;
  $('along').ariaPressed = tapping;
  if (!tapping) return say('');
  desk.along_again();
  if (!mine.beat) $('beat').click();
  if (!playing) toggle();
  return say(`Play any key on each beat, ${desk.along_taps()} times.`);
};

// A tap lay this many milliseconds after the beat, with the offset as it is.
function tapped(ms) {
  if (!tapping) return;
  if (!Number.isFinite(ms)) return say('Tap while the four bars go.');
  const left = desk.along_tap(ms);
  if (left) return say(`${left} more.`);
  const answer = desk.along_answer();
  if (!Number.isFinite(answer)) {
    const why = new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.along_reason(), desk.along_reason_length()));
    return say(`Once more: ${why}.`);
  }
  shown.along = answer;
  $('along').click();
  const wanted = Math.round(mine.offset + answer);
  setOffset(wanted);
  const most = wanted === mine.offset ? '' : ' That is as far as this page goes.';
  const taken = mine.offset === 0 ? 'as they come' : `${Math.abs(mine.offset)} ms ${mine.offset < 0 ? 'later' : 'earlier'}`;
  return say(`Your taps lay ${Math.abs(Math.round(answer))} ms ${answer < 0 ? 'before' : 'after'} the beat. Your keys are now taken ${taken}.${most}`);
}

// ───────────────────────── play and stop ─────────────────────────

$('play').onclick = toggle;
document.addEventListener('keydown', (event) => {
  if (event.target.closest?.('button, input')) return;
  const z = event.code === 'KeyZ' && (event.metaKey || event.ctrlKey);
  if (event.code !== 'Space' && !z) return;
  event.preventDefault();
  if (z) $(event.shiftKey ? 'redo' : 'undo').click();
  else toggle();
});

// Notes are only in this page.
window.addEventListener('beforeunload', (event) => { if (shown.played?.length) event.preventDefault(); });

// ───────────────────────── what sound.js asks of a page ─────────────────────────

// The messages the engine takes before its first block: all that the desk has, and the offset.
function first() {
  return [all(), { tap: { offset: mine.offset } }];
}

function level() {
  return Number($('volume').value) / 100;
}

// The beat that is heard: from 0, or -1 when the round does not go. With it comes the frame it began on.
function light(step, message) {
  const went = Boolean(head);
  head = step >= 0 ? { beat: step, frame: message.frame } : undefined;
  canvas.dataset.beat = step;
  if (head && !went) requestAnimationFrame(turn);
  if (!head) draw();
}

const HINTS = ['Press Play, and what you play over the four bars is written.', 'What you play now is written.'];
function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').setAttribute('aria-label', playing ? 'Stop' : 'Play the four bars');
  if (!playing && tapping) $('along').click();
  // The line that says what to do, unless the page has just said something else.
  if (!text('status') || HINTS.includes(text('status'))) say(HINTS[Number(playing)]);
}

function say(text) {
  $('status').textContent = text;
}

sliders.volume.show(Number($('volume').value));
show();
showPlaying();
