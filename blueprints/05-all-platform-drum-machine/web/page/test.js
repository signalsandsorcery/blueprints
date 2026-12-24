
// ───────────────────────── test.html only ─────────────────────────
//
// The page's own proof, in any browser: open test.html and press the button. It works the real controls, then
// measures what the worklet put out. Nothing is judged by ear, and the loudspeaker stays silent.

const PPQ = 26880; // ticks in a quarter note, as `procession` counts them
const results = make('pre', '', { style: 'grid-column: 1; margin: 24px auto; white-space: pre-wrap; font: 13px/1.5 ui-monospace, monospace' });
const start = make('button', '', { id: 'run', style: 'padding: 10px 20px; margin: 20px; border: 1px solid; border-radius: 8px' }, 'Run the checks');
document.body.append(start, results);

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let failures = 0;
function check(name, good, measured) {
  if (!good) failures += 1;
  results.append(`${good ? 'PASS' : 'FAIL'}  ${name}: ${measured}\n`);
}

function setDial(id, value) {
  $(id).value = value;
  $(id).dispatchEvent(new Event('input'));
}
function setGrid({ meter, tempo, swing, steps }) {
  $('meter').querySelector(`[data-meter="${meter}"]`).click();
  setDial('tempo', tempo);
  setDial('swing', swing);
  $('clear').click();
  // One click is a hit, two are an accent.
  steps.forEach((line, pad) => line.forEach((value, step) => {
    for (let click = 0; click < value; click++) cells[pad][step].button.click();
  }));
}

// Render `seconds` with no loudspeaker. Returns the left channel and the light's messages.
async function render(rate, seconds, first) {
  const offline = new OfflineAudioContext(2, Math.ceil(rate * seconds), rate);
  const node = await drumMachine(offline, first);
  const lights = [];
  node.port.onmessage = ({ data }) => { if (data.frame !== undefined) lights.push(data); };
  node.connect(offline.destination);
  const began = performance.now();
  const buffer = await offline.startRendering();
  const ms = performance.now() - began;
  await sleep(50); // the last messages
  return { samples: buffer.getChannelData(0), lights, ms };
}

// Where a step must sound, worked out here from the tempo and nothing else: frames from the start of the bar.
function frameOf(step, { tempo, swing }, rate) {
  const eighth = PPQ / 2;
  const tick = Math.floor(step / 2) * eighth + (step % 2 ? Math.floor((eighth * swing) / 100) : 0);
  return Math.ceil(((tick / PPQ) * 60 * rate) / tempo - 1e-6);
}

// The largest difference between what was rendered and each hit's own sound pasted at its frame.
function difference(samples, hits, sounds) {
  const rest = Float32Array.from(samples);
  for (const { pad, value, frame } of hits) {
    const one = sounds[pad][value];
    for (let i = 0; i < one.length && frame + i < rest.length; i++) rest[frame + i] -= one[i];
  }
  return rest.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
}

async function exactFrames(meter, tempo, swing, rate) {
  const { steps } = METERS[meter];
  // Every step has one drum, and hits and accents take turns. No open hat: the closed one would fade it.
  const order = [0, 1, 2, 4, 5, 6, 7];
  const wanted = { meter, tempo, swing, steps: EMPTY_STEPS() };
  for (let step = 0; step < steps; step++) wanted.steps[order[(step * 3) % 7]][step] = 1 + (step % 2);
  setGrid(wanted);

  const sounds = [];
  for (const pad of order) {
    sounds[pad] = [];
    for (const value of [1, 2]) {
      sounds[pad][value] = (await render(rate, 0.5, [{ pattern }, { tap: { pad, value } }])).samples;
    }
  }

  const bar = frameOf(steps, { tempo, swing }, rate);
  const seconds = (2 * bar) / rate;
  const { samples, lights } = await render(rate, seconds, [{ pattern }, { play: true }]);
  const origin = lights[0]?.frame ?? 0;
  const hits = [];
  for (let n = 0; n < 2 * steps; n++) {
    const step = n % steps;
    const pad = order[(step * 3) % 7];
    const frame = origin + Math.floor(n / steps) * bar + frameOf(step, wanted, rate);
    if (frame < samples.length) hits.push({ pad, value: 1 + (step % 2), frame, step });
  }

  const name = `${meter}, ${tempo} bpm, swing ${swing} %, ${rate} Hz`;
  const left = difference(samples, hits, sounds);
  check(`${name}: every step sounds on its frame`, left < 1e-5,
    `${hits.length} hits; the output minus each sound at its frame leaves ${left.toExponential(1)}`);
  const late = hits.map((hit, n) => (n === 5 ? { ...hit, frame: hit.frame + 1 } : hit));
  const seen = difference(samples, late, sounds);
  check(`${name}: one hit one frame off would show`, seen > 1e-3, `it leaves ${seen.toExponential(1)}`);
  const wrong = hits.filter(({ frame, step }, n) => lights[n]?.frame !== frame || lights[n]?.step !== step);
  check(`${name}: the light is told the same frames`, wrong.length === 0, `${hits.length - wrong.length} of ${hits.length}`);
}

// Notes the context's frame of every sound that follows 5 ms of silence.
const EARS = `registerProcessor('ears', class extends AudioWorkletProcessor {
  silent = 1e9;
  process([[input]]) {
    if (input) for (let i = 0; i < input.length; i++) {
      if (input[i] === 0) this.silent++;
      else { if (this.silent > sampleRate / 200) this.port.postMessage(currentFrame + i); this.silent = 0; }
    }
    return true;
  }
});`;

async function lightAndSound() {
  // The closed hat is 40 ms long, so on every step there is silence before the next one.
  const every = { meter: '4/4', tempo: 120, swing: 58, steps: EMPTY_STEPS() };
  every.steps[2].fill(2);
  setGrid(every);
  const { context, node, volume } = await open();
  // This leaves the engine unconnected for a moment, which must not shift the light.
  volume.disconnect();
  await context.audioWorklet.addModule(URL.createObjectURL(new Blob([EARS], { type: 'text/javascript' })));
  const ears = new AudioWorkletNode(context, 'ears');
  const onsets = [];
  ears.port.onmessage = ({ data }) => onsets.push(data);
  node.connect(ears).connect(context.destination);

  const seen = [];
  let looking = true;
  (function look() {
    if (!looking) return;
    // After the page has drawn: the light in the document, the time, and what the browser says of the loudspeaker.
    requestAnimationFrame(() => setTimeout(() => {
      const box = document.querySelector('#grid .row .cell.lit');
      seen.push({ now: performance.now(), clock: clockReading(live), step: box ? cells[0].findIndex((cell) => cell.box === box) : -1 });
      look();
    }));
  }());

  $('play').click();
  await sleep(3000);
  setDial('tempo', 95);
  await sleep(2500);
  setDial('swing', 66);
  await sleep(2500);
  looking = false;
  $('play').click();
  await sleep(400);
  node.disconnect(ears);
  volume.connect(context.destination);

  // The two clocks run at one speed, so the middle of all the readings is what was heard when. The page cannot know
  // that while it plays, and this does not use the page's estimate.
  const clock = seen.map((s) => s.clock).sort((a, b) => a - b)[seen.length >> 1];
  for (const s of seen) s.heard = (clock + s.now / 1000) * context.sampleRate;
  // The nth sound is step n. The limit: never ahead, and behind by at most the time between two pictures, because a
  // page can change only then, and 10 ms for the page's careful reading of the clock.
  const picture = seen.length > 1 ? (seen.at(-1).heard - seen[0].heard) / (seen.length - 1) : 0;
  const ms = (frames) => (frames * 1000) / context.sampleRate;
  let wrong = 0;
  let behind = 0;
  const moved = new Set();
  for (const { heard, step } of seen) {
    const at = onsets.findLastIndex((frame) => frame <= heard);
    if (at < 0 ? step === -1 : step === at % STEPS) {
      if (at >= 0 && !moved.has(at)) { moved.add(at); behind = Math.max(behind, heard - onsets[at]); }
    } else if (at >= 0 && step === (at ? (at - 1) % STEPS : -1) && ms(heard - onsets[at]) <= ms(picture) + 10) {
      behind = Math.max(behind, heard - onsets[at]);
    } else {
      wrong += 1;
      const off = [heard - onsets[at], heard - onsets[at + 1]].map((f) => ms(f).toFixed(1));
      results.append(`      wrong: step ${step + 1} lit ${off[0]} ms after sound ${at} and ${off[1]} ms after the next\n`);
    }
  }
  check('the light is on the step that is heard', wrong === 0 && moved.size > 50 && ms(behind) <= ms(picture) + 10,
    `${seen.length} pictures, ${moved.size} steps, ${wrong} wrong; the light is at most ${ms(behind).toFixed(0)} ms behind the sound, a picture is ${ms(picture).toFixed(0)} ms`);
  const reported = (context.outputLatency ?? 0) * 1000;
  results.append(`      the browser reports ${reported.toFixed(0)} ms from the engine to the loudspeaker\n`);
}

// What a locked phone leaves behind: a context that stands still and will not go on.
async function afterALock() {
  const { context: stuck } = await open();
  $('play').click();
  await sleep(300);
  await stuck.suspend();
  stuck.resume = () => new Promise(() => {});
  document.dispatchEvent(new Event('visibilitychange'));
  await sleep(600);
  check('after a lock the page shows that it stopped', !playing && lit === -1, `playing ${playing}, light ${lit}`);
  // A browser can tell a script from a finger, so this press has to be a real one.
  start.textContent = 'Now press Play once';
  for (let wait = 0; wait < 600 && !playing; wait++) await sleep(50);
  const pressed = performance.now();
  start.textContent = 'Run the checks';
  while (lit < 0 && performance.now() - pressed < 3000) await sleep(10);
  check('and one press starts it again', live?.context !== stuck && live?.context.state === 'running' && lit >= 0,
    `${live?.context.state ?? $('status').textContent}, the first step lit after ${(performance.now() - pressed).toFixed(0)} ms`);
  $('play').click();
  await sleep(400);
}

async function speed() {
  const full = { meter: '4/4', tempo: 174, swing: 50, steps: PADS.map(() => row('Xx'.repeat(8))) };
  const { samples, ms } = await render(48000, 60, [{ pattern: full }, { play: true }]);
  const peak = samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  check('all eight drums on every step stay under the limiter’s ceiling', peak > 0.5 && peak <= 0.7080, `peak ${peak.toFixed(4)}`);
  const share = ms / 600;
  check('it is far faster than it needs to be', share < 25, `60 s took ${ms.toFixed(0)} ms, ${share.toFixed(2)} % of one core`);
}

function links() {
  const back = Object.values(BEATS).every((p) => same(read(write(p)), p));
  check('a link gives the same pattern back', back, write(BEATS.Seven));
  const broken = ['', '1', '2-44-120-50-0.0.0.0.0.0.0.0', '1-44-120-50-0.0.0', '1-44-x-50-0.0.0.0.0.0.0.0', '1-44-120-50-zzzzzz.0.0.0.0.0.0.0'];
  check('a broken link is refused', broken.every((t) => read(t) === null), `${broken.length} kinds`);
  check('the last change is stored', store.get('pattern') === write(pattern), store.get('pattern'));
}

start.onclick = async () => {
  start.disabled = true;
  const before = copy(pattern);
  // Made in the press itself: some browsers let a page start sound only then.
  open();
  try {
    await exactFrames('4/4', 120, 50, 48000);
    await exactFrames('7/8', 133, 62, 44100);
    await exactFrames('4/4', 97, 71, 48000);
    links();
    await speed();
    await lightAndSound();
    await afterALock();
  } catch (error) {
    check('the checks ran', false, error.stack ?? error);
  }
  change(() => { pattern = before; });
  results.append(failures ? `${failures} FAILED` : 'ALL PASSED');
};
