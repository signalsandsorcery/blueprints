// The player's own checks.

// Noise from a fixed recipe, in which every frame differs from every other, as a WAV file of 32-bit floats.
function noise(name, seed, frames, rate) {
  const samples = new Float32Array(frames);
  let state = seed;
  for (let n = 0; n < frames; n++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    samples[n] = (state >>> 16) / 65536 - 0.5;
  }
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * frames, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, rate, true);
  header.setUint32(28, 4 * rate, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * frames, true);
  return Object.assign(new File([header, samples], name), { samples });
}

async function messagesFor(...blobs) {
  const messages = [];
  for (const [id, blob] of blobs.entries()) await deliver({ id, blob }, (message) => messages.push(message));
  return messages;
}

// The first frame at which two stretches differ, or −1.
const differs = (a, b) => (a.length === b.length ? a.findIndex((x, n) => x !== b[n]) : 0);
const said = (at) => (at < 0 ? 'bit for bit' : `first difference at frame ${at}`);

async function exactFrames(rate) {
  const [one, two] = [noise('one', 1, 50123, rate), noise('two', 2, 31007, rate)];
  const messages = [...await messagesFor(one, two), { track: { id: 0, gain: 1, at: 0 } }, { next: { id: 1, gain: 1 } }, { play: true }];
  const { samples, lights } = await render(rate, 82000 / rate, messages);
  const both = Float32Array.from([...one.samples, ...two.samples]);
  check(`${rate} Hz: two files with no gap`, differs(samples.subarray(0, both.length), both) < 0, said(differs(samples.subarray(0, both.length), both)));
  const seen = Float32Array.from([...one.samples, 0, ...two.samples]).subarray(0, both.length);
  check(`${rate} Hz: one frame of silence between them would show`, differs(seen, both) === 50123, said(differs(seen, both)));
  const change = lights.find(({ id }) => id === 1);
  check(`${rate} Hz: the page is told the frame`, change?.frame === 50123 && change.at === 0, `${change?.frame}`);

  const fade = Math.ceil(rate / 200);
  const jump = await render(rate, 0.5, [...messages, { seek: 40321 }]);
  const landed = differs(jump.samples.subarray(fade, 9000), one.samples.subarray(40321 + fade, 49321));
  check(`${rate} Hz: a jump lands on its exact frame`, landed < 0, `${said(landed)} after ${fade} frames of fade`);

  const [from, to] = [3000, 9000];
  const round = await render(rate, 30000 / rate, [...messages, { loop: [from, to] }]);
  const off = [0, 1, 2].map((n) => to + n * (to - from))
    .map((at) => differs(round.samples.subarray(at + fade, at + to - from), one.samples.subarray(from + fade, to)));
  check(`${rate} Hz: three rounds of a loop begin on their frames`, off.every((at) => at < 0), off.map(said).join(', '));
}

async function speed() {
  const blob = noise('minute', 3, 44100 * 60, 44100);
  const { ms } = await render(48000, 60, [...await messagesFor(blob), { track: { id: 0, gain: 1, at: 0 } }, { play: true }]);
  check('it is far faster than it needs to be', ms < 15000, `60 s of a 44.1 kHz file at 48 kHz took ${ms.toFixed(0)} ms, ${(ms / 600).toFixed(2)} % of one core`);
}

const key = (name) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name }));
const heardAt = () => Math.floor(seconds(+$('wave').ariaValueNow));
const chosenRow = () => [...$('list').children].findIndex((row) => row.querySelector('[aria-current]'));
async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
function point(type, part) {
  const box = $('wave').getBoundingClientRect();
  $('wave').dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: box.left + part * box.width, clientY: box.top + 20 }));
}

async function thePage() {
  $('wave').setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  await demo;
  await add([noise('one.wav', 4, 48000 * 20, 48000), noise('two.wav', 5, 44100 * 10, 44100), new File(['ID3 not a sound this player reads'], 'three.mp3')]);
  check('files are listed, and the demo makes way', $('list').children.length === 2 && $('name').textContent === 'one.wav', `${$('list').children.length} files, ${$('name').textContent}`);
  check('a file it cannot read is named', $('status').textContent.includes('three.mp3: not a WAV or AIFF file'), $('status').textContent);
  const huge = hugeFile('huge.wav');
  await add([huge]);
  checkHuge(huge, $('status').textContent);
  await checkDropped();

  key(' ');
  const plays = await until(() => moving);
  await sleep(600);
  const ran = here();
  check('Space plays', plays && playing && ran > 0.3 * 48000, `at ${$('time').textContent}`);
  point('pointerdown', 0.5);
  point('pointerup', 0.5);
  await until(() => moving);
  check('a press in the middle of the wave goes there', heardAt() === 10, `at ${$('time').textContent} of 0:20`);
  key('ArrowRight');
  await until(() => moving);
  check('the right arrow goes on 5 seconds', heardAt() === 15, `at ${$('time').textContent}`);

  point('pointerdown', 0.2);
  point('pointermove', 0.225);
  point('pointermove', 0.25);
  point('pointerup', 0.25);
  let [least, most] = [Infinity, 0];
  await until(() => moving);
  for (let n = 0; n < 60; n++) {
    await sleep(40);
    least = Math.min(least, here() / 48000);
    most = Math.max(most, here() / 48000);
  }
  check('a drag marks a stretch, and it repeats', loop && least >= 3.99 && least < 4.1 && most > 4.9 && most <= 5.03, `from ${least.toFixed(2)} s to ${most.toFixed(2)} s; ${$('stretch').textContent}`);
  key('Escape');
  check('Escape ends the loop', !loop && $('loopOff').disabled, $('stretch').textContent || 'no loop');

  // Close to the end: the next file begins by itself, and the page follows.
  await until(() => next, 5000);
  seek(48000 * 19.6);
  const went = await until(() => chosenRow() === 1);
  await sleep(300);
  check('the next file begins by itself', went && playing && $('name').textContent === 'two.wav' && here() > 0, `${$('name').textContent} at ${$('time').textContent}`);
  seek(44100 * 9.7);
  await until(() => !playing);
  check('at the end of the list it stops', !playing && !moving && $('play').ariaLabel === 'Play', `at ${$('time').textContent}`);
  key(' ');
  await until(() => moving);
  check('and Play begins the file again', playing && here() < 44100, `at ${$('time').textContent}`);
  key('ArrowUp');
  await until(() => moving);
  check('the up arrow goes to the file before', chosenRow() === 0 && playing, $('name').textContent);
  // Many wishes at once: the last one counts.
  for (const name of ['ArrowDown', 'ArrowUp', 'ArrowDown', 'ArrowRight']) key(name);
  await until(() => moving);
  await sleep(200);
  check('of many quick presses the last one counts', chosenRow() === 1 && cued === current && here() > 5 * 44100 && here() < 6 * 44100, `${$('name').textContent} at ${$('time').textContent}`);

  point('pointerdown', 0.2);
  point('pointermove', 0.3);
  $('list').querySelector('.file').click();
  point('pointermove', 0.4);
  point('pointerup', 0.4);
  check('a file chosen during a drag ends the drag', !loop && $('loopOff').disabled && $('name').textContent === 'one.wav', $('stretch').textContent || 'no loop');
  await until(() => moving);
  key(' ');
  await until(() => !moving);
}

// The end of a file comes twice while the page is hidden. Without its help the engine knows only one file ahead.
async function inTheBackground() {
  await add([6, 7].map((seed) => noise(`short ${seed}.wav`, seed, 48000 * 2, 48000)));
  await add([noise('last.wav', 8, 48000 * 20, 48000)]);
  const [one, two, last] = list.slice(-3);
  select(one, 0, true);
  const ready = await until(() => next === two);
  let went = false;
  await inAnotherTab(async (hide) => {
    hide();
    went = await until(() => current === last && moving, 9000);
  });
  check('in another tab the list plays on, and the page follows', ready && went && playing, `${$('name').textContent} at ${$('time').textContent}`);
  if (playing) key(' ');
  await until(() => !moving);
}

const restore = () => {};

async function checks() {
  checkOutline();
  checkClock();
  $('volume').value = 0;
  setLevel();
  await exactFrames(48000);
  await exactFrames(44100);
  await speed();
  await thePage();
  await inTheBackground();
}
