// The slow-downer's own checks.

const RATE = 48000;

// A tone of 400 hertz, 120 frames to a wave, as a WAV file of 32-bit floats.
function tone(name, frames) {
  const samples = Float32Array.from({ length: frames }, (_, n) => 0.5 * Math.sin((2 * Math.PI * (n % 120)) / 120));
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * frames, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, RATE, true);
  header.setUint32(28, 4 * RATE, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * frames, true);
  return Object.assign(new File([header, samples], name), { samples });
}

// What the page sends an engine that gets the open song, and then these messages.
function messagesFor(...more) {
  const messages = [];
  hand({ node: { port: { postMessage: (message) => messages.push(message) } } });
  return [...messages, ...more];
}

const largestStep = (x) => x.reduce((most, now, n) => (n ? Math.max(most, Math.abs(now - x[n - 1])) : 0), 0);
// The tone's pitch, from the places where it goes up through zero.
function hertz(x) {
  const ups = [];
  for (let n = 1; n < x.length; n++) if (x[n - 1] < 0 && x[n] >= 0) ups.push(n - 1 + x[n - 1] / (x[n - 1] - x[n]));
  return (RATE * (ups.length - 1)) / (ups.at(-1) - ups[0]);
}

async function theSound() {
  const file = tone('tone.wav', RATE * 4);
  await openFile(file);
  const own = largestStep(file.samples.subarray(0, 240));
  const plain = await render(RATE, 1, messagesFor({ speed: 1, play: true }));
  const off = plain.samples.subarray(400).findIndex((x, n) => x !== file.samples[400 + n]);
  check('at 100 % the song is not changed', off < 0, off < 0 ? 'bit for bit' : `first difference at frame ${off + 400}`);
  const half = await render(RATE, 7.5, messagesFor({ speed: 0.5, play: true }));
  const hz = hertz(half.samples.subarray(400));
  check('at 50 % it has the same pitch', Math.abs(hz - 400) < 0.4, `${hz.toFixed(2)} Hz`);
  const up = await render(RATE, 7.5, messagesFor({ speed: 0.5, pitch: 12, play: true }));
  const higher = hertz(up.samples.subarray(4000));
  check('an octave up it is twice as high', Math.abs(higher - 800) < 0.8, `${higher.toFixed(2)} Hz`);
  const [last, far] = [half, up].map(({ lights }) => lights.at(-1));
  check('and goes on as fast as before', Math.abs(last.at - far.at) < 200, `${Math.abs(last.at - far.at).toFixed(0)} frames apart`);
  check('at 50 % it goes half as far', Math.abs(last.at + (7.5 * RATE - last.frame) / 2 - 3.75 * RATE) < 200, `at ${(last.at / RATE).toFixed(3)} s of the song`);

  const rounds = await render(RATE, 7, messagesFor({ speed: 0.6, training: [0.2, 1], part: [RATE, 2 * RATE + 60], seek: RATE, play: true }));
  const starts = [];
  let round = 0;
  for (const light of rounds.lights) if (light.round > round) { starts.push(light); round = light.round; }
  const long = starts.map(({ frame }, n) => (frame - (starts[n - 1]?.frame ?? 0)) / RATE);
  const right = [0.6, 0.8, 1, 1].every((speed, n) => Math.abs(long[n] - 1 / speed) < 0.035);
  check('faster each time: 60, 80, 100 and 100 %', right, long.map((x) => `${x.toFixed(2)} s`).join(', '));
  const sound = rounds.samples.subarray(400);
  const step = largestStep(sound);
  check('one tone through all rounds, with no seam', step < 1.01 * own, `the largest step ${step.toFixed(4)}, the tone's own ${own.toFixed(4)}`);
}

// Save gives the part once, as the audio thread plays it, and then it fades out.
async function theFile() {
  await openFile(tone('tone.wav', RATE * 4));
  setSpeed(70);
  setPitch(3);
  choose(RATE, 2 * RATE);
  const [left, right] = await wavSamples(await wavFile(32));
  const { samples } = await render(RATE, 2, messagesFor({ ...settings(), part: [0, 0], seek: RATE, play: true }));
  const long = Math.ceil(RATE / 0.7);
  const apart = (late) => samples.subarray(late, late + long).reduce((most, x, n) => Math.max(most, Math.abs(x - left[n])), 0);
  check('the file is what is heard, sample for sample', apart(0) === 0 && left.every((x, n) => x === right[n]), `${long} frames, ${apart(0)} off`);
  check('one frame late would be noticed', apart(1) > 1e-3, `${apart(1).toFixed(4)} off`);
  const end = Math.abs(left.at(-1));
  check('it is the part once, and ends in silence', left.length >= long && left.length < long + 500 && end < 1e-4 && largestStep(left.subarray(long)) < 0.05, `${left.length} frames, the last is ${end.toExponential(1)}`);
  const part = await pressSave();
  check('its name says what it is', part.name === 'tone, 1.0 to 2.0 s, 70 percent, +3 semitones.wav', part.name);
  choose(0, 0);
  setPitch(0);
  const whole = await pressSave();
  const seconds = (await wavSamples(await wavFile(32)))[0].length / RATE;
  check('with no part it is the whole song', whole.name === 'tone, 70 percent.wav' && Math.abs(seconds - 4 / 0.7) < 0.02, `${seconds.toFixed(3)} s, ${whole.name}`);
}

async function speedOfIt() {
  const { ms } = await render(RATE, 7.5, messagesFor({ speed: 0.5, pitch: 12, play: true }));
  check('it is far faster than it needs to be', ms < 2500, `7.5 s at 50 %, an octave up, took ${ms.toFixed(0)} ms, ${(ms / 75).toFixed(2)} % of one core`);
}

const press1 = (name) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name }));
async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
function point(type, share) {
  const box = $('wave').getBoundingClientRect();
  $('wave').dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: box.left + share * box.width, clientY: box.top + 20 }));
}
function drag2(from, to) {
  point('pointerdown', from);
  point('pointermove', (from + to) / 2);
  point('pointermove', to);
  point('pointerup', to);
}

async function thePage() {
  $('wave').setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  await openFile(tone('long.wav', RATE * 20));
  check('a file is opened', $('name').textContent === 'long.wav' && $('length').textContent === 'of 0:20', `${$('name').textContent} ${$('length').textContent}`);
  await openFile(new File(['ID3 not a sound this app reads'], 'song.mp3'));
  check('one it cannot read is refused, and the song stays', $('status').textContent.includes('song.mp3: not a WAV or AIFF file') && frames === RATE * 20, $('status').textContent);

  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  await checkDropped();

  setSpeed(50);
  press1(' ');
  await until(() => moving);
  const [from, began] = [here(), performance.now()];
  await sleep(1500);
  const went = (here() - from) / RATE / ((performance.now() - began) / 1000);
  check('Space plays, and the line goes at half the speed', playing && Math.abs(went - 0.5) < 0.05, `${went.toFixed(2)} of the song's speed`);

  drag2(0.5, 0.55);
  let [least, most] = [Infinity, 0];
  await sleep(300);
  for (let n = 0; n < 60; n++) {
    await sleep(40);
    [least, most] = [Math.min(least, here() / RATE), Math.max(most, here() / RATE)];
  }
  check('a drag chooses a part, and it repeats', part[0] === 10 * RATE && part[1] === 11 * RATE && least >= 9.99 && most > 10.8 && most <= 11.01, `from ${least.toFixed(2)} s to ${most.toFixed(2)} s; ${$('part').textContent}`);
  drag2(0.55, 0.6);
  check('its edge can be moved', part[0] === 10 * RATE && part[1] === 12 * RATE, $('part').textContent);

  setSpeed(90);
  drag2(0.7, 0.72);
  $('training').click();
  await until(() => speed === 100, 6000);
  check('Faster each time moves the dial', speed === 100 && $('speed').ariaValueText === '100 %', `${$('speedText').textContent}, ${$('round').textContent}`);
  $('training').click();
  $('closer').click();
  check('Closer shows the part large, with the song above', !$('overview').hidden && shown()[1] - shown()[0] < 0.6 * RATE, `${((shown()[1] - shown()[0]) / RATE).toFixed(2)} s in view`);
  press1('Escape');
  check('Escape chooses the whole song', part[0] === part[1] && $('overview').hidden, $('part').textContent);

  seek(RATE * 19.7);
  await until(() => !playing);
  check('at the end it stops', !playing && !moving, `at ${$('time').textContent}`);
  press1(' ');
  await until(() => moving);
  check('and Play begins the song again', playing && here() < RATE, `at ${$('time').textContent}`);
  press1(' ');
  await until(() => !moving);
}

async function checks() {
  checkClock();
  $('volume').value = 0;
  setLevel();
  await demo;
  await theSound();
  await theFile();
  await speedOfIt();
  await thePage();
  await stopWhileItStarts();
}

const restore = () => {};
