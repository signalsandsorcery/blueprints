// Best take's own checks.

const RATE = 48000;

// A tone of 400 hertz, 120 frames to a wave, as a WAV file of 32-bit floats.
function tone(name, seconds, loud = 0.5, rate = RATE) {
  const size = Math.round(seconds * rate);
  const samples = Float32Array.from({ length: size }, (_, n) => loud * Math.sin((2 * Math.PI * (n % 120)) / 120));
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * size, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, rate, true);
  header.setUint32(28, 4 * rate, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * size, true);
  return new File([header, samples], name);
}

// What the page sends an engine that gets the open takes, and then these messages.
function messagesFor(...more) {
  const messages = [];
  hand({ node: { port: { postMessage: (message) => messages.push(message) } } });
  return [...messages, ...more];
}

// The samples of a WAV file with one channel of 24 bits.
async function samplesOf(blob) {
  const view = new DataView(await blob.arrayBuffer());
  return Float32Array.from({ length: (view.byteLength - 44) / 3 }, (_, n) => (view.getUint16(44 + 3 * n, true) + view.getInt8(46 + 3 * n) * 65536) / 8388607);
}

// How far what was rendered is from this round, played again and again. The sound comes in during 10 ms before it, so that a
// note on the first frame keeps its attack.
const LEAD = RATE / 100;
function apart(samples, round) {
  let most = 0;
  for (let n = LEAD; n < samples.length; n++) most = Math.max(most, Math.abs(samples[n] - round[(n - LEAD) % round.length]));
  return most;
}
const largestStep = (x) => x.reduce((most, now, n) => (n ? Math.max(most, Math.abs(now - x[n - 1])) : 0), 0);

async function theSound() {
  const alike = ['1.wav', '2.wav', '3.wav'].map((name) => tone(name, 1.5));
  await openFiles(alike);
  const whole = new Float32Array(desk.memory.buffer, desk.take_samples(0), frames).slice();
  for (let n = 0; n < 60; n++) desk.use_take(n % 3, (n * 7919) % 60000, (n * 7919) % 60000 + 3000);
  planned();
  const cuts = plan.length - 1; // 17 are left of these swipes, counted frame by frame
  const same = await render(RATE, 4, messagesFor({ plan, seek: 0, play: true }));
  const off = apart(same.samples, whole);
  check('the same take three times: no cut is heard', off === 0 && cuts === 17, `${cuts} cuts, ${off ? `${off.toExponential(1)} apart` : 'bit for bit'}`);

  await openFiles([tone('1.wav', 1.5), tone('2.wav', 1.5, -0.5)]);
  use(1, 0.5 * RATE + 30, RATE + 30);
  const { samples } = await render(RATE, 4, messagesFor({ plan, seek: 0, play: true }));
  const [step, own] = [largestStep(samples), 0.5 * 2 * Math.sin(Math.PI / 120)];
  check('two waves that are opposites, cut at their loudest: no click', step < 1.2 * own, `the largest step ${step.toFixed(4)}, the tone's own ${own.toFixed(4)}`);
  const saved = await samplesOf(wavFile());
  const { length } = saved;
  const far = apart(samples, saved);
  check('what is saved is what is heard', length === frames && far < 1.3e-7, `${length} frames, at most ${far.toExponential(1)} apart: the file has 24 bits`);

  const { ms } = await render(RATE, 60, messagesFor({ plan, seek: 0, play: true }));
  check('it is far faster than it needs to be', ms < 6000, `a minute took ${ms.toFixed(0)} ms, ${(ms / 600).toFixed(2)} % of one core`);
}

const pressKey = (key, target = document.body) => target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key }));
async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
function point(canvas, type, share) {
  const box = canvas.getBoundingClientRect();
  canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: box.left + share * box.width, clientY: box.top + 20 }));
}
function swipe(canvas, from, to) {
  point(canvas, 'pointerdown', from);
  point(canvas, 'pointermove', (from + to) / 2);
  point(canvas, 'pointermove', to);
  point(canvas, 'pointerup', to);
}
const words = () => $('plan').textContent;
const about = (frame, seconds) => Math.abs(frame / RATE - seconds) < 0.02;

async function thePage() {
  const waves = [$('best'), ...lanes.map(({ lane }) => lane.querySelector('.wave'))];
  for (const wave of waves) wave.setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  await openFiles([tone('take 10.wav', 2, 0.4), tone('take 2.wav', 2, 0.1)]);
  check('files are takes, in the order of their names', names.join() === 'take 2,take 10' && lanes[2].lane.hidden && frames === 2 * RATE, `${names.join(', ')}; ${words()}`);

  const kept = words();
  for (const [what, files, says] of [
    ['one that is no sound', [new File(['ID3 not a sound this app reads'], 'song.mp3')], 'song.mp3'],
    ['two sample rates', [tone('a.wav', 1), tone('b.wav', 1, 0.5, 44100)], '44100 Hz'],
    ['four files', ['a', 'b', 'c', 'd'].map((name) => tone(`${name}.wav`, 1)), '4 files'],
  ]) {
    await openFiles(files);
    check(`${what}: refused, and the takes stay`, $('status').textContent.includes(says) && names.length === 2 && words() === kept, $('status').textContent);
  }
  const huge = hugeFile('huge.wav');
  await openFiles([huge]);
  checkHuge(huge, $('status').textContent);
  await checkDropped();

  pressKey(' ');
  await until(() => moving);
  const [from, began] = [here(), performance.now()];
  await sleep(1000);
  const went = ((here() - from + frames) % frames) / RATE / ((performance.now() - began) / 1000);
  check('Space plays, and the line goes with the sound', playing && Math.abs(went - 1) < 0.05, `${went.toFixed(2)} seconds in a second`);
  const said = $('best').getAttribute('aria-valuetext');
  check('a screen reader hears the place in whole seconds', /^0:0[01](,|$)/.test(said), said);

  // The engine's own sound, before the volume.
  const ear = new AnalyserNode(live.context, { fftSize: 4096 });
  live.node.connect(ear);
  const heard = new Float32Array(4096);
  const loud = () => {
    ear.getFloatTimeDomainData(heard);
    return heard.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  };
  const quiet = await until(() => Math.abs(loud() - 0.1) < 0.01);
  lanes[1].lane.querySelector('.all').click();
  check('take B is heard as soon as it is chosen', quiet && await until(() => Math.abs(loud() - 0.4) < 0.01, 1000), `level ${loud().toFixed(2)}, before it 0.10`);
  pressKey('z');
  check('and Undo is heard too', await until(() => Math.abs(loud() - 0.1) < 0.01, 1000) && plan.length === 1, `level ${loud().toFixed(2)}`);

  swipe(waves[2], 0.25, 0.5);
  check('a swipe across B: it is heard there', plan.length === 3 && about(plan[1][0], 0.5) && about(plan[2][0], 1) && plan[1][1] === 1, words());
  swipe(waves[0], 0.5, 0.75);
  check('its cut can be moved', plan.length === 3 && about(plan[2][0], 1.5), words());
  pressKey('z');
  check('the whole way is one step for Undo', about(plan[2][0], 1), words());
  const [there, undos] = [words(), desk.can_undo()];
  point(waves[0], 'pointerdown', 0.5);
  point(waves[0], 'pointermove', 0.6);
  const pulled = words();
  waves[0].dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Escape' }));
  check('Escape puts a cut back that is being pulled', pulled !== there && words() === there && desk.can_undo() === undos, `${pulled}; ${words()}`);
  const places = plan.map(([from]) => from);
  waves[0].dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'ArrowRight', altKey: true }));
  const cut = plan.findIndex(([from], n) => from !== places[n]);
  const told = waves[0].getAttribute('aria-valuetext');
  check('Alt and an arrow move a cut, and a screen reader hears where to', cut > 0 && told.endsWith(`, cut at ${clock(plan[cut][0])}`) && /\d\.\d$/.test(told), told);
  waves[0].dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Alt' }));
  pressKey('z');
  check('one step for Undo too', words() === there, words());
  pressKey('z');
  check('and so is the swipe', plan.length === 1 && $('undo').disabled, words());
  // With Alt and an arrow some browsers go back a page, and the takes would be gone with it.
  const back = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'ArrowLeft', altKey: true });
  waves[0].dispatchEvent(back);
  check('without a cut Alt and an arrow do nothing, and the browser does not get them', back.defaultPrevented && plan.length === 1 && names.length === 2, words());

  pressKey(' ');
  const still = await until(() => !moving && loud() < 1e-4);
  check('Space stops it', still && !playing, `level ${loud().toFixed(5)}`);
  point(waves[0], 'pointerdown', 0.3);
  point(waves[0], 'pointerup', 0.3);
  pressKey('b');
  check('B takes B from here to the end', plan.length === 2 && about(plan[1][0], 0.6) && plan[1][1] === 1, words());
  await openFiles([tone('one.wav', 1)]);
  check('new takes begin anew', plan.length === 1 && !desk.can_undo() && here() === 0 && !playing, words());
}

async function checks() {
  checkClock();
  $('volume').value = 0;
  setLevel();
  await theSound();
  await thePage();
  await stopWhileItStarts();
}

const restore = () => {};
