// The arranger's own checks.

// A sound as a WAV file of 32-bit floats, one channel.
function wavOf(name, samples, rate = RATE) {
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * samples.length, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, rate, true);
  header.setUint32(28, 4 * rate, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * samples.length, true);
  return new File([header, samples], name);
}
const wave = (seconds, hertz) => Float32Array.from({ length: seconds * RATE }, (_, n) => 0.4 * Math.sin((2 * Math.PI * n * hertz) / RATE));

// What the page sends an engine that gets the song, and then these messages.
function messagesFor(...more) {
  const messages = [];
  const before = handed;
  handed = 0;
  handSounds({ node: { port: { postMessage: (message) => messages.push(message) } } });
  handed = before;
  return [...messages, { plan: numbers() }, ...more];
}

// The left channel of what Save would write, as floats.
async function savedSamples() {
  const all = new Float32Array(await (await wavFile(32)).slice(-8 * desk.length()).arrayBuffer());
  return all.filter((_, n) => n % 2 === 0);
}

const firstOther = (a, b, count) => {
  for (let n = 0; n < count; n++) if (a[n] !== b[n]) return n;
  return -1;
};
const largestStep = (x) => x.reduce((most, now, n) => (n ? Math.max(most, Math.abs(now - x[n - 1])) : 0), 0);
const same = (other) => (other < 0 ? 'bit for bit' : `first difference at frame ${other}`);

async function theSound() {
  const long = desk.length();
  const whole = await render(RATE, long / RATE + 0.1, messagesFor({ play: 0 }));
  const file = await savedSamples();
  let other = firstOther(whole.samples, file, long);
  check('what is played is what is saved', file.length === long && other < 0, `${(long / RATE).toFixed(1)} s, ${same(other)}`);
  check('and it ends on its last frame', whole.lights.at(-1).ended && whole.lights.at(-1).at === long, `frame ${whole.lights.at(-1).at}`);
  check('it is far faster than it needs to be', whole.ms < 40 * (long / RATE), `${(long / RATE).toFixed(0)} s took ${whole.ms.toFixed(0)} ms, ${(whole.ms / (10 * (long / RATE))).toFixed(2)} % of one core`);

  // Cut everywhere, and it is still the same song.
  const before = clips.length;
  for (let n = 1; n < 60; n++) desk.cut(0, Math.round((n * long) / 60) + n);
  changed();
  const pieces = clips.length;
  const cutUp = await render(RATE, long / RATE, messagesFor({ play: 0 }));
  other = firstOther(cutUp.samples, whole.samples, long);
  check('cut into pieces it is the same song', pieces > before + 100 && other < 0, `${before} clips became ${pieces}, ${same(other)}`);
  while (clips.length > before && desk.undo()) changed();
}

const key = (name, shiftKey = false) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name, shiftKey }));
async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
function point(type, frame, track, down = 0.6) {
  const box = canvas.getBoundingClientRect();
  $('timeline').dispatchEvent(new PointerEvent(type, {
    bubbles: true, pointerId: 1, pointerType: 'mouse',
    clientX: box.left + ((frame - view[0]) / (view[1] - view[0])) * box.width, clientY: box.top + RULER + (track + down) * lane(),
  }));
}
function dragOver([from, track, down], [to, other]) {
  point('pointerdown', from, track, down);
  point('pointermove', (from + to) / 2, other, down);
  point('pointermove', to, other, down);
  point('pointerup', to, other, down);
}

async function thePage() {
  $('timeline').setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  $('clear').click();
  await addFiles([wavOf('one.wav', wave(4, 400)), new File(['ID3 not a sound this app reads'], 'song.mp3')], 0, 0);
  check('a file is added, and one it cannot read is refused', clips.length === 1 && clips[0].frames === 4 * RATE && $('status').textContent.includes('song.mp3: not a WAV or AIFF file'), $('status').textContent);
  const huge = hugeFile('huge.wav');
  await addFiles([huge], 0, 0);
  checkHuge(huge, $('status').textContent);
  await checkDropped();
  await addFiles([wavOf('other rate.wav', wave(1, 100).subarray(0, 22050), 22050)], 1, 0);
  check('one at another sample rate is brought to this one', Math.abs(clips[1].frames - RATE) < 2, `22050 frames at 22 050 Hz became ${clips[1].frames}`);
  key('Delete');

  showAll();
  dragOver([RATE, 0, 0.6], [RATE * 2.02, 2]);
  check('a drag moves the clip, and it goes to the beat', clips[0].start === RATE && clips[0].track === 2, $('chosen').textContent);
  dragOver([clips[0].end, 2, 0.6], [RATE * 4, 2]);
  check('its end can be moved', clips[0].start === RATE && clips[0].end === RATE * 4, $('chosen').textContent);
  dragOver([clips[0].start, 2, 0.1], [RATE * 2, 2]);
  check('its fade can be drawn', Math.abs(clips[0].rise - RATE) < view[1] / 200, `${(clips[0].rise / RATE).toFixed(2)} s`);
  key('r');
  key('ArrowLeft', true);
  key('ArrowLeft', true);
  const [one, two] = heard;
  check('Repeat, and two steps back: the two fade into each other', clips.length === 2 && one.fall === RATE && two.rise === RATE, `over ${one.fall / RATE} s`);
  setDial('level', -6);
  setDial('level', -12);
  $('level').dispatchEvent(new Event('change'));
  const lower = clip().gain;
  $('undo').click();
  check('a slide of the level is one step', Math.abs(lower - 10 ** (-12 / 20)) < 1e-6 && clip().gain === 1, `${$('levelText').textContent} after Undo, ${lower.toFixed(4)} before`);
  const before = clip().start;
  setDial('level', -6);
  key('ArrowRight', true);
  setDial('level', -12);
  check('and what is done in the middle of it stays', clip().start > before && Math.abs(clip().gain - lower) < 1e-6, $('chosen').textContent);
  $('level').dispatchEvent(new Event('change'));
  for (let n = 0; n < 3; n++) $('undo').click();

  while (desk.undo());
  while (desk.redo());
  changed();
  const settled = clips.length;

  // Changes while it plays: no click, and the line goes on. The tone of the clip is smooth, so a click would stand out.
  seek(RATE * 1.5);
  key(' ');
  await until(() => moving);
  const [from, began, rate] = [here(), soundTime(), soundRate()];
  for (let n = 0; n < 40; n++) {
    key('ArrowRight', true);
    await sleep(20);
    $('undo').click();
    await sleep(20);
  }
  const went = (here() - from) / RATE / (soundTime() - began);
  check('it plays on while it is changed 80 times', playing && clips.length === settled && Math.abs(went - 1) < 0.05, `${went.toFixed(3)} seconds for each second of sound${rate()}`);
  key(' ');
  await until(() => !moving);

  // The same without a loudspeaker, where every sample can be looked at.
  const plan = numbers();
  key('ArrowRight', true);
  const moved = numbers();
  $('undo').click();
  const offline = new OfflineAudioContext(2, 2 * RATE, RATE);
  const node = await engineIn(offline, messagesFor({ play: RATE }));
  node.connect(offline.destination);
  for (let n = 1; n < 20; n++) {
    offline.suspend(n * 0.09).then(async () => {
      node.port.postMessage({ plan: n % 2 ? moved : plan });
      await sleep(10);
      offline.resume();
    });
  }
  const samples = (await offline.startRendering()).getChannelData(0);
  const step = largestStep(samples);
  // The tone's own largest step, and what two of them can add while one fades into the other within 5 ms.
  const most = 0.4 * ((2 * Math.PI * 400) / RATE) * 2 + (2 * 0.4) / 240;
  check('and no change makes a click', step > 0.01 && step < most, `the largest step is ${step.toFixed(4)}, a click would be over ${most.toFixed(4)}`);
}

async function checks() {
  $('volume').value = 0;
  setLevel();
  $('snap').value = '1';
  await theSound();
  await thePage();
  await stopWhileItStarts();
}

const restore = () => { unsaved = false; };
