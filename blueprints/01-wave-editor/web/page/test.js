// The editor's own checks.

// Noise from a fixed recipe, in which every frame differs from every other, as a WAV file of 32-bit floats.
function noise(title, seed, count, hertz) {
  const samples = new Float32Array(count);
  let state = seed;
  for (let n = 0; n < count; n++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    samples[n] = (state >>> 16) / 65536 - 0.5;
  }
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * count, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, hertz, true);
  header.setUint32(28, 4 * hertz, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * count, true);
  return Object.assign(new File([header, samples], title), { samples });
}

// The samples in the file that Save makes, read here with no help from the editor.
async function savedSamples() {
  const bytes = await (await wavFile(32)).arrayBuffer();
  const view = new DataView(bytes);
  for (let at = 12; at < bytes.byteLength;) {
    const size = view.getUint32(at + 4, true);
    if (view.getUint32(at) === 0x64617461) return new Float32Array(bytes.slice(at + 8, at + 8 + size)); // "data"
    at += 8 + size + (size % 2);
  }
  throw new Error('the saved file has no sound');
}

// The first frame at which two stretches differ, or −1.
const differs = (a, b) => (a.length === b.length ? a.findIndex((x, n) => x !== b[n]) : 0);
const said = (at) => (at < 0 ? 'bit for bit' : `first difference at frame ${at}`);
function same(what, a, b) {
  const at = differs(a, b);
  check(what, at < 0, `${a.length} frames, ${said(at)}`);
}

const key = (name, more = {}) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name, ...more }));
const control = (name, more = {}) => key(name, { ctrlKey: true, ...more });
const press1 = (word) => [...document.querySelectorAll('[data-run]')].find((made) => made.textContent === word).click();
async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
function point(type, part, more = {}) {
  const box = $('wave').getBoundingClientRect();
  $('wave').dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: box.left + part * box.width, clientY: box.top + 60, ...more }));
}
function dragOver(from, to) {
  point('pointerdown', from);
  point('pointermove', (from + to) / 2);
  point('pointermove', to);
  point('pointerup', to);
}

async function theSamples(hertz) {
  const file = noise('noise.wav', hertz, 90001, hertz);
  await openFile(file);
  select(20011, 61234);
  control('x');
  check(`${hertz} Hz: a cut`, frames === 90001 - 41223 && $('kind').textContent.endsWith('2 pieces'), `${frames} frames, ${$('kind').textContent}`);
  control('v');
  same(`${hertz} Hz: cut, then paste at the same place, is the file`, await savedSamples(), file.samples);

  select(5000, 30000);
  press1('Reverse');
  press1('Fade in');
  select(40000, 41000);
  press1('Copy');
  select(70000, 70000);
  press1('Paste');
  select(10000, 20000);
  press1('Delete');
  select(50000, 60000);
  press1('Normalize');
  // The worklet itself, with what the page sends it.
  const messages = [];
  hand((message) => messages.push(message), new Set());
  const { samples, lights, ms } = await render(hertz, (frames + 4000) / hertz, [...messages, { play: 0 }]);
  const saved = await savedSamples();
  same(`${hertz} Hz: after seven edits, what is saved is what is played`, samples.subarray(0, frames), saved);
  check(`${hertz} Hz: then silence`, samples.subarray(frames).every((x) => x === 0), `${samples.length - frames} frames`);
  check(`${hertz} Hz: the page is told where it ends`, lights.some(({ frame, ended }) => ended && frame === frames), `${lights.map(({ frame }) => frame)}`);
  results.append(`      ${(frames / hertz).toFixed(1)} s took ${ms.toFixed(0)} ms\n`);

  const [from, to] = [31000, 39000];
  const loop = await render(hertz, 30000 / hertz, [...messages, { span: [from, to, true] }, { play: from }]);
  const fade = Math.ceil(hertz / 200);
  const off = [0, 1, 2].map((n) => n * (to - from))
    .map((at) => differs(loop.samples.subarray(at + fade, at + to - from), saved.subarray(from + fade, to)));
  check(`${hertz} Hz: three rounds of a loop begin on their frames`, off.every((at) => at < 0), off.map(said).join(', '));

  while (!$('undo').disabled) $('undo').click();
  same(`${hertz} Hz: with every edit undone it is the file`, await savedSamples(), file.samples);
  while (!$('redo').disabled) $('redo').click();
  same(`${hertz} Hz: with every edit done again it is what it was`, await savedSamples(), saved);
}

async function theJoins() {
  const file = noise('joins.wav', 7, 60000, 48000);
  await openFile(file);
  select(20000, 35000);
  key('Delete');
  const raw = Float32Array.from([...file.samples.subarray(0, 20000), ...file.samples.subarray(35000)]);
  const smoothed = await savedSamples();
  $('smooth').click();
  same('smoothing off: the join is the two sides as they are', await savedSamples(), raw);
  $('smooth').click();
  const changedFrames = smoothed.reduce((list, x, n) => (x === raw[n] ? list : [...list, n]), []);
  check('smoothing on: only the 5 ms before the join are changed', changedFrames.length > 200 && changedFrames[0] >= 19760 && changedFrames.at(-1) < 20000,
    `${changedFrames.length} frames, ${changedFrames[0]} to ${changedFrames.at(-1)}`);
}

async function anotherFile() {
  await openFile(noise('other.wav', 9, 44100, 44100));
  select(0, 22050);
  press1('Copy');
  await openFile(noise('page.wav', 8, 48000, 48000));
  key('End');
  control('v');
  check('half a second from a 44.1 kHz file is half a second here', frames === 48000 + 24000, `${frames - 48000} frames`);
  const messages = [];
  hand((message) => messages.push(message), new Set());
  const { samples } = await render(48000, frames / 48000, [...messages, { play: 0 }]);
  same('and it plays as it is saved', samples, await savedSamples());
}

async function thePage() {
  await openFile(noise('page.wav', 8, 48000 * 10, 48000));
  dragOver(0.2, 0.4);
  check('a drag selects', Math.abs(selection[0] - 96000) < 500 && Math.abs(selection[1] - 192000) < 500, $('selection').textContent);
  const drawn = [...selection];
  point('pointerdown', 0.5, { shiftKey: true });
  const pressed = [...selection];
  point('pointermove', 0.55);
  point('pointermove', 0.6);
  point('pointerup', 0.6);
  check('with Shift a press moves the end, and the hand goes on from there',
    pressed[0] === drawn[0] && Math.abs(pressed[1] - 240000) < 500 && selection[0] === drawn[0] && Math.abs(selection[1] - 288000) < 500, `${pressed}, then ${selection}`);
  select(...drawn);
  key(' ');
  const plays = await until(() => moving);
  await sleep(500);
  const at = here();
  check('Space plays the selection', plays && playing && at > selection[0] && at < selection[1], `at ${$('time').textContent}`);
  await until(() => !playing);
  check('and it stops at its end', !playing && Math.abs(place.at - selection[1]) < 2, `at ${place.at}, the end is ${selection[1]}`);

  $('loop').click();
  dragOver(0.5, 0.55);
  key(' ');
  await until(() => moving);
  let [least, most] = [Infinity, 0];
  for (let n = 0; n < 50; n++) {
    await sleep(30);
    [least, most] = [Math.min(least, here()), Math.max(most, here())];
  }
  check('a selection in a loop', playing && least >= selection[0] && most <= selection[1] + 100 && place.frame > 24000,
    `from ${(least / 48000).toFixed(2)} s to ${(most / 48000).toFixed(2)} s, ${$('selection').textContent}`);
  press1('Fade out');
  await sleep(300);
  check('an edit while it plays, and it plays on', playing && moving && desk.edits_done() === 1 && !$('status').textContent.includes('refused'), $('status').textContent);
  key('Delete');
  await sleep(300);
  check('deleting what plays goes on behind it', playing && frames < 480000 && !$('status').textContent.includes('refused'), `${$('length').textContent}, ${$('status').textContent}`);
  key(' ');
  $('loop').click();
  control('z');
  control('z');
  check('Undo by the keys', frames === 480000 && desk.edits_done() === 0 && $('undo').disabled, `${$('length').textContent}`);

  point('pointerdown', 0.2);
  point('pointermove', 0.4);
  key('Delete');
  const left = [...selection];
  point('pointermove', 0.6);
  point('pointerup', 0.6);
  check('an edit during a drag ends the drag', desk.edits_done() === 1 && left[0] === left[1] && `${selection}` === `${left}`, $('selection').textContent);
  control('z');

  select(100000, 100000);
  for (let n = 0; n < 30; n++) $('closer').click();
  const seen = shown[1] - shown[0];
  check('zoom to single samples', seen === 16 && shown[0] <= 100000 && shown[1] >= 100000, `${seen} frames in view, from ${shown[0].toFixed(1)}`);
  key('ArrowRight');
  check('and the arrow moves by one', selection[0] === 100001, `${selection[0]}`);
  $('toAll').click();
  check('and all of it again', shown[0] === 0 && shown[1] === 480000, `${shown[1]} frames`);

  await openFile(new File(['ID3 not a sound this editor reads'], 'three.mp3'));
  check('a file it cannot read is named, and the open one stays', $('status').textContent.includes('three.mp3: not a WAV or AIFF file') && frames === 480000 && name === 'page.wav', $('status').textContent);
  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  await checkDropped();
  key(' ');
  await until(() => moving);
  key(' ');
  await until(() => !moving);
}

async function speed() {
  await openFile(noise('ten minutes.wav', 10, 48000 * 600, 48000));
  let began = performance.now();
  select(48000 * 100, 48000 * 200);
  key('Delete');
  const cut = performance.now() - began;
  began = performance.now();
  look(0, frames);
  desk.view(0, 0, frames, 2000);
  const drawn = performance.now() - began;
  check('ten minutes: an edit and a picture take no time', cut < 100 && drawn < 100, `cutting 100 s took ${cut.toFixed(1)} ms, drawing ${drawn.toFixed(1)} ms`);
  await openFile(noise('page.wav', 8, 48000 * 10, 48000));
}

const restore = () => {};

async function checks() {
  checkClock();
  window.confirm = () => true; // The checks throw their edits away.
  $('wave').setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  await demo;
  $('volume').value = 0;
  setLevel();
  if (snapping) $('snap').click();
  if (!smooth) $('smooth').click();
  await theSamples(48000);
  await theSamples(44100);
  await theJoins();
  await anotherFile();
  await speed();
  await thePage();
  await stopWhileItStarts();
}
