// The checks of "play it in".

const firstSound = (samples) => samples.findIndex((x) => x !== 0);
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const notesOf = (list) => Array.from({ length: list.length / 5 }, (_, n) => [...list.subarray(5 * n, 5 * n + 5)]);
const type = (kind, code = 'KeyA') => document.dispatchEvent(new KeyboardEvent(kind, { code, bubbles: true }));
const picture = () => new Promise(requestAnimationFrame);
const ms = (ticks) => (ticks * 60000) / (PPQ * mine.tempo);
const BEAT = 28800; // frames of a beat at 48 kHz and 100 beats a minute
async function until(so, most = 3000) {
  for (const end = performance.now() + most; performance.now() < end; await sleep(20)) if (so()) return true;
  return so();
}

// A MIDI keyboard that is made up, over the stand-in that every test page begins with. This page asks for no microphone.
const madeUp = { name: 'a made-up keyboard', onmidimessage: null };
let asked = 0; // how often the page asked for a MIDI keyboard
const requestMIDIAccess = async () => {
  asked += 1;
  return { inputs: new Map([['one', madeUp]]), onstatechange: null };
};
requestMIDIAccess.ours = true;
if (window.__standIn) Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: requestMIDIAccess });

// A phone is 390 wide. Nothing may make the page wider than the screen, and the keys stay at the bottom of the screen.
function fits() {
  // As the page is when it is opened: the button that runs these checks lies below it.
  scrollTo(0, 0);
  const [wide, keys, play, round] = [document.documentElement.scrollWidth, ...['keyboard', 'play', 'round'].map((id) => $(id).getBoundingClientRect())];
  const narrow = innerWidth <= 760;
  const together = !narrow || (keys.bottom <= innerHeight && play.top >= 0 && round.bottom <= keys.top);
  check('the page is no wider than the screen, and on a phone Play, the four bars and the keys are seen together', wide <= innerWidth && together,
    `${wide} of ${innerWidth} px wide; ${narrow ? `the keys end at ${Math.round(keys.bottom)} of ${innerHeight}, the four bars at ${Math.round(round.bottom)} above the keys at ${Math.round(keys.top)}` : 'not a phone'}`);
}

function controls() {
  const lines = [...$('lines').querySelectorAll('button')];
  const chosen = lines.filter((button) => button.ariaPressed === 'true').map((button) => button.textContent);
  check('the page has the desk’s numbers', PPQ === 26880 && BEATS === 16 && Number($('tempo').min) === desk.slowest() && Number($('tempo').max) === desk.fastest() && lines.length === 6 && chosen.join() === '1/16',
    `${PPQ} ticks in a quarter note, ${BEATS} beats, tempo ${$('tempo').min} to ${$('tempo').max}, ${lines.length} kinds of lines, chosen: ${chosen}`);
}

// With no loudspeaker and no clock: the engine gets what a new engine gets from the page, and plays.
async function onItsFrame(name, tick) {
  const { samples, lights } = await render(48000, 11, [...first(), { play: true }]);
  const began = lights.find(({ step }) => step === 0)?.frame;
  const want = began + Math.round((tick * BEAT) / PPQ);
  const at = firstSound(samples);
  check(name, Math.abs(at - want) <= 2, `tick ${tick} is frame ${want}; it sounds from frame ${at}`);
  return lights;
}

async function theRound() {
  mine.beat = false;
  desk.played(2 * PPQ + 1234, PPQ, 60, 100);
  show();
  const lights = await onItsFrame('a note of the four bars sounds on the frame of its tick', 2 * PPQ + 1234);
  const beats = lights.filter(({ step }) => step >= 0);
  const even = beats.every(({ step, frame }, n) => step === n % 16 && Math.abs(frame - beats[0].frame - n * BEAT) <= 1);
  check('the beats are told on their frames, and come round', beats.length >= 17 && even, `${beats.length} beats in 11 s`);
  mine.beat = true;
  $('clear').click();
  const alone = await render(48000, 2, [...first(), { play: true }]);
  check('the beat alone is heard, under the instrument’s ceiling', loudest(alone.samples) > 0.02 && loudest(alone.samples) <= 0.708, `peak ${loudest(alone.samples).toFixed(3)}`);
  const quiet = await render(48000, 1, first());
  check('and nothing sounds before Play', loudest(quiet.samples) === 0, `peak ${loudest(quiet.samples)}`);
}

// The real thing, muted: the four bars go, and a letter is pressed.
async function playedIn() {
  type('keydown');
  await sleep(150);
  type('keyup');
  await sleep(250);
  check('a key before Play sounds and is not written', shown.played.length === 0 && text('status') === HINTS[0], `${shown.played.length / 5} notes; "${text('status')}"`);
  $('play').click();
  await until(() => head?.beat >= 1, 8000);
  await picture();
  const [wanted, went] = [tickNow(), performance.now()];
  type('keydown');
  await sleep(200);
  const came = performance.now();
  type('keyup');
  await until(() => shown.played.length > 0);
  const [, start, length, key, velocity] = notesOf(shown.played)[0] ?? [];
  const [off, long] = [ms(start - wanted), ms(length)];
  check('a key played while the four bars go is written where the playhead was', key === 60 && velocity === 100 && Math.abs(off) <= 40 && Math.abs(long - (came - went)) <= 25,
    `key ${key}; it lies ${off?.toFixed(1)} ms from the playhead; down for ${(came - went).toFixed(0)} ms, written as ${long?.toFixed(0)} ms`);
  check('and the page says so', $('round').getAttribute('aria-label') === 'The four bars: 1 note played, and all sound, tightened 0 %' && $('tempo').disabled, $('round').getAttribute('aria-label'));
  return start;
}

// The browser stops asking the engine for frames for a while, as when its node is taken out of the sound's path. The
// browser's count of frames goes on and the engine's does not, and a key must still lie where the playhead is.
async function afterASilence() {
  const { node, volume } = await open();
  if (!playing) $('play').click();
  await until(() => head?.beat >= 0, 8000);
  node.disconnect();
  await sleep(700);
  node.connect(volume);
  // Until the engine has the browser's word again: it gets one ten times a second.
  await sleep(400);
  const before = shown.played.length;
  await picture();
  const wanted = tickNow();
  type('keydown', 'KeyD');
  await sleep(120);
  type('keyup', 'KeyD');
  await until(() => shown.played.length > before);
  const [, start] = notesOf(shown.played).find((note) => note[3] === 64) ?? [];
  const round = PPQ * 16;
  const off = ms(((start - wanted + round * 1.5) % round) - round / 2);
  check('after the engine was not asked for frames for 0.7 s, a key still lies where the playhead is', Math.abs(off) <= 40, `it lies ${off?.toFixed(1)} ms from the playhead`);
  $('undo').click();
}

async function tightened(start) {
  const sixteenth = PPQ / 4;
  setDial('tighten', 100);
  const [, tight, length] = notesOf(shown.sounding)[0];
  const kept = notesOf(shown.played)[0][1];
  check('Tighten at 100 % puts it on the nearest sixteenth, and what was played is kept', tight % sixteenth === 0 && Math.abs(tight - start) <= sixteenth / 2 && kept === start && text('tightenText').replace(/\s+/g, ' ').trim() === '100 %',
    `played on tick ${start}, it sounds on ${tight}, which is sixteenth ${tight / sixteenth}; the control shows "${text('tightenText').replace(/\s+/g, ' ').trim()}"`);
  $('play').click();
  mine.beat = false;
  await onItsFrame('and the engine plays it there', tight);
  mine.beat = true;
  $('lines').querySelectorAll('button')[0].click();
  const quarter = notesOf(shown.sounding)[0][1];
  $('ends').querySelectorAll('button')[1].click();
  const [, begins, lasts] = notesOf(shown.sounding)[0];
  check('other lines, and a note that keeps its end', quarter % PPQ === 0 && begins === quarter && begins + lasts === start + length,
    `to the nearest quarter note it begins on tick ${quarter}; keeping its end it is ${lasts} ticks long and ends on ${begins + lasts}, played to ${start + length}`);
  const steps = [];
  for (const id of ['undo', 'undo', 'undo', 'redo', 'clear', 'undo']) {
    $(id).click();
    steps.push(`${id}: ${shown.played.length / 5} ${desk.tighten_now() / 10} % 1/${desk.lines_now()} ${desk.ends_now() ? 'end' : 'length'}`);
  }
  const want = ['undo: 1 100 % 1/4 length', 'undo: 1 100 % 1/16 length', 'undo: 1 0 % 1/16 length', 'redo: 1 100 % 1/16 length', 'clear: 0 100 % 1/16 length', 'undo: 1 100 % 1/16 length'];
  check('Undo, Redo and Clear, each one step, and the controls follow', steps.join('; ') === want.join('; ') && $('tighten').value === '100', steps.join('; '));
}

async function tapAlong() {
  const before = shown.played.length;
  $('along').click();
  const began = playing && mine.beat && tapping;
  let beat = head?.beat;
  for (let taps = 0, end = performance.now() + 20000; taps < 8 && performance.now() < end;) {
    await picture();
    if (head && head.beat !== beat) {
      beat = head.beat;
      type('keydown');
      await sleep(60);
      type('keyup');
      taps += 1;
    }
  }
  await until(() => !tapping);
  // The eighth key comes up after the tapping has ended. It is still a tap.
  await sleep(300);
  check('tap along: eight keys as the light moves give the offset, and write no note, not even as the last one comes up',
    began && !tapping && Number.isFinite(shown.along) && shown.along > -20 && shown.along < 80 && mine.offset === Math.round(shown.along) && $('offset').value === String(mine.offset) && shown.played.length === before,
    `it began to play by itself: ${began}; the taps lay ${shown.along?.toFixed(1)} ms after the beat; the offset is ${mine.offset} ms; "${text('status')}"`);
  setDial('offset', 0);
}

async function midiKeyboard() {
  // Before the press nobody was asked: not the made-up keyboard, and not the stand-in that was there as the page loaded.
  const [before, by] = [shown.played.length / 5, asked + window.__asked];
  $('midi').click();
  await until(() => madeUp.onmidimessage);
  const said = text('status');
  await until(() => head?.beat >= 0);
  madeUp.onmidimessage({ data: Uint8Array.of(0x90, 67, 90), timeStamp: performance.now() });
  await sleep(150);
  // As many keyboards say that a key came up.
  madeUp.onmidimessage({ data: Uint8Array.of(0x90, 67, 0), timeStamp: performance.now() });
  await until(() => shown.played.length / 5 > before);
  // The notes are listed in the order of the four bars, not of the playing: the one of key 67 is looked for.
  const [, , length, key, velocity] = notesOf(shown.played).find((note) => note[3] === 67) ?? [];
  check('a MIDI keyboard is asked for by its button alone, and its keys are written', by === 0 && asked === 1 && window.__asked === 0 && key === 67 && velocity === 90 && length > 0 && said === 'Playing from a made-up keyboard.',
    `asked ${by} times before the press and ${asked} after; "${said}"; key ${key} struck ${velocity}, ${Math.round(length)} ticks long`);
}

function saved() {
  const click = HTMLAnchorElement.prototype.click;
  let name;
  HTMLAnchorElement.prototype.click = function () { name = this.download; };
  $('save').click();
  HTMLAnchorElement.prototype.click = click;
  const head = String.fromCharCode(...(shown.file ?? []).slice(0, 4));
  check('Save MIDI gives a MIDI file', head === 'MThd' && name === 'play-it-in.mid', `${shown.file?.length} bytes that begin with ${head}, as ${name}`);
}

// The most the page can ask for: sixteen keys held for all four bars, and the beat.
async function speed() {
  const held = Float64Array.from(Array.from({ length: 16 }, (_, n) => [n + 1, 0, ROUND, 40 + 3 * n, 60]).flat());
  const set = { tempo: 240, beat: true, notes: held };
  const { samples, ms: took } = await render(48000, 20, [{ set }, { play: true }]);
  const peak = loudest(samples);
  check('sixteen voices are far faster than they need to be', peak > 0.1 && peak <= 0.708 && took / 200 < 25, `20 s took ${took.toFixed(0)} ms, ${(took / 200).toFixed(2)} % of one core; peak ${peak.toFixed(3)}`);
  // A change is worked out on the audio thread, between two blocks. The most notes there can be, on this page's thread:
  const { instance: { exports: probe } } = await WebAssembly.instantiate(wasm);
  probe.start(48000);
  const many = Float64Array.from(Array.from({ length: 1024 }, (_, n) => [n + 1, Math.floor((n * ROUND) / 1024), PPQ / 8, 36 + (n % 48), 80]).flat());
  let [taken, most] = [true, 0];
  for (let turn = 0; turn < 20; turn++) {
    new Float64Array(probe.memory.buffer, probe.plan_room(1024), many.length).set(many);
    const began = performance.now();
    taken = Boolean(probe.plan_set()) && taken;
    most = Math.max(most, performance.now() - began);
    probe.render(128);
  }
  results.append(`      measured, not judged: giving the engine 1,024 notes took ${most.toFixed(2)} ms at most; a block of 128 frames is 2.67 ms${taken ? '' : '; REFUSED'}\n`);
}

function restore() {
  if (tapping) $('along').click();
  if (playing) $('play').click();
  desk.clear();
  desk.tighten(0);
  desk.lines(16, 0, 500);
  desk.ends(0);
  mine.beat = true;
  setDial('offset', 0);
  changed();
}

async function checks() {
  const ours = window.__standIn === true && navigator.requestMIDIAccess.ours === true && navigator.mediaDevices.getUserMedia.ours === true;
  check('no real device can be asked: the MIDI keyboard and the microphone are stand-ins', ours, `${ours}`);
  if (!ours) throw new Error('a real device could be asked: nothing is pressed');
  fits();
  controls();
  await theRound();
  const start = await playedIn();
  await tightened(start);
  $('play').click();
  await tapAlong();
  await midiKeyboard();
  await afterASilence();
  saved();
  await aChangeBeforeHiding(() => setDial('tighten', 50), (message) => message.set !== undefined);
  restore();
  await sleep(500);
  await lightAndSound(16, 8, () => Number(canvas.dataset.beat), () => sleep(7000));
  await speed();
  await stopWhileItStarts();
}
