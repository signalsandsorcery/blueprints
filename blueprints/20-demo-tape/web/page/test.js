// The checks of the demo tape: first the engine alone, called as the worklet calls it, then hands on the real page. No microphone is
// opened: a tone from an oscillator takes its place.

const wait = async (what, ms = 4000) => {
  // Asked once each time: a sound that was heard can be between two beats when it is asked about again.
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
};
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const OFF = ABOUT.level[0];
const FAST = ABOUT.tempo[1];

// What a 24-bit stereo WAV holds, one side of it.
function channelOf(bytes, side) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const frames = (bytes.length - 44) / 6;
  return Float32Array.from({ length: frames }, (_, n) => (view.getUint16(44 + 6 * n + 3 * side, true) + view.getInt8(46 + 6 * n + 3 * side) * 65536) / 8388607);
}

async function machine(rate, bpm = FAST) {
  const engine = (await WebAssembly.instantiate(wasm)).instance.exports;
  engine.start(rate);
  engine.tempo(bpm);
  const reports = [];
  let now = 0;
  let last = 0;
  let widest = 0;
  const one = {
    engine, reports, got: new Float32Array(engine.frames()),
    get now() { return now; },
    get widest() { return widest; },
    // `sound(frame)` is what comes in, and `there(frame)` says whether that block comes at all.
    run(frames, sound = () => 0, there = () => true) {
      const out = new Float32Array(Math.ceil(frames / 128) * 128);
      for (let at = 0; at < out.length; at += 128, now += 128) {
        const comes = there(now);
        engine.input_there(comes ? 1 : 0);
        if (comes) new Float32Array(engine.memory.buffer, engine.input(), 128).set(Float32Array.from({ length: 128 }, (_, n) => sound(now + n)));
        engine.render(128);
        out.set(new Float32Array(engine.memory.buffer, engine.output(0), 128), at);
        if (at % 1280 && at + 128 < out.length) continue;
        const slot = engine.slot();
        const from = engine.fresh();
        const report = { state: engine.state(), slot, lost: engine.lost(), frames: engine.fresh_frames() };
        if (from) one.got.set(new Float32Array(engine.memory.buffer, from, report.frames), engine.fresh_at());
        reports.push(report);
      }
      // Also from the run before to this one: a change is heard from its first sample on.
      widest = Math.abs(out[0] - last);
      for (let n = 1; n < out.length; n++) widest = Math.max(widest, Math.abs(out[n] - out[n - 1]));
      last = out.at(-1);
      return out;
    },
    save() {
      const size = engine.save(24);
      return channelOf(new Uint8Array(engine.memory.buffer, engine.saved(), size).slice(), 0);
    },
  };
  return one;
}
// A sound that is another one at every frame, and never 0.
const mark = (n) => 0.5 * Math.sin(n * 0.7311 + 0.3) + 0.01;

// The largest difference between what came out and `due`, up to one factor for the whole: how loud the middle of the pan is, is the
// engine's own rule. The first 3 ms fade in and the last 10 ms out.
function apart(out, due, rate) {
  const [begin, end] = [Math.ceil(rate * 0.003) + 1, out.length - Math.ceil(rate / 100) - 1];
  let top = begin;
  for (let n = begin; n < end; n++) if (Math.abs(due(n)) > Math.abs(due(top))) top = n;
  const by = out[top] / due(top);
  let most = 0;
  for (let n = begin; n < end; n++) most = Math.max(most, Math.abs(out[n] / by - due(n)));
  return { most, by };
}

async function theEngine(rate) {
  let most = 0;
  let least = 1;
  let same = true;
  for (const late of [0, 1, 127, 128, 5000]) {
    const one = await machine(rate);
    const length = one.engine.frames();
    one.run(1280);
    one.engine.record(1, late);
    const down = one.engine.downbeat();
    one.run(down - one.now + length + late + 512, (frame) => mark(frame - down - late));
    one.engine.mix(1, 0, 0, OFF);
    const { most: off, by } = apart(one.save(), mark, rate);
    most = Math.max(most, off);
    least = Math.min(least, by);
    same &&= one.got.every((x, n) => Math.abs(x - mark(n)) < 1e-6) && one.reports.at(-1).state === 3;
  }
  check(`${rate} Hz: what comes in is what is saved, frame by frame, however late it arrives`, most < 1e-6 && least > 0.5, `at most ${most.toExponential(1)} apart`);
  check(`${rate} Hz: and what the page is told of it`, same, 'every sample');

  const holes = await machine(rate);
  holes.engine.record(0, 0);
  const down = holes.engine.downbeat();
  check(`${rate} Hz: one bar counts in, after a fade of 10 ms`, Math.abs(down - rate / 100 - (ABOUT.beats * 60 * rate) / FAST) <= 1, `${down} frames`);
  const gone = [30, 31, 90].map((n) => (Math.floor(down / 128) + n) * 128);
  holes.run(down + holes.engine.frames() + 512, (frame) => mark(frame - down), (block) => !gone.includes(block));
  holes.engine.mix(0, 0, 0, OFF);
  const missing = (n) => gone.includes(Math.floor((n + down) / 128) * 128);
  const { most: off } = apart(holes.save(), (n) => (missing(n) ? 0 : mark(n)), rate);
  const lost = Math.max(...holes.reports.map((report) => report.lost));
  check(`${rate} Hz: three blocks that do not arrive are silence of their length, and are counted`, off < 1e-6 && lost === 384, `${lost} frames lost, the rest at most ${off.toExponential(1)} apart`);
  check(`${rate} Hz: a take that is there is not recorded over, and holds the tempo`, !holes.engine.record(0, 0) && !holes.engine.tempo(100) && holes.engine.frames() === Math.round((BEATS * 60 * rate) / FAST), `${holes.engine.frames()} frames`);

  // Choosing among takes while it plays: a loud steady tone in one and nothing in the others.
  const { engine, run } = holes;
  const room = engine.take_room(2, engine.frames());
  new Float32Array(engine.memory.buffer, room, engine.frames()).fill(0.5);
  engine.take_set(2);
  engine.mix(1, 0, 0, OFF); // there is no such take: silence
  run(rate / 10);
  let widest = 0;
  for (let n = 0; n < 8; n++) {
    engine.mix(n % 2 ? 2 : 1, 0, 0, OFF);
    run(rate / 20);
    widest = Math.max(widest, holes.widest);
  }
  check(`${rate} Hz: another take is chosen without a click`, widest < 0.01, `the largest step is ${widest.toFixed(4)}, a cut would be 0.5`);

  // A note that rings through the whole take, moved both ways: round and round, no step at its new beginning, its end or the seam.
  for (const by of [rate / 25, -rate / 25]) {
    const ringing = await machine(rate);
    const all = ringing.engine.frames();
    new Float32Array(ringing.engine.memory.buffer, ringing.engine.take_room(0, all), all).fill(0.5);
    ringing.engine.take_set_at(0, by);
    ringing.engine.mix(0, 0, 0, OFF);
    ringing.engine.play();
    ringing.run(2.5 * all);
    check(`${rate} Hz: a ringing take moved ${by > 0 ? 'later' : 'earlier'} by 40 ms does not click`, ringing.widest > 0 && ringing.widest < 0.01, `the largest step is ${ringing.widest.toFixed(4)}, a cut would be 0.5`);
  }

  const early = await machine(rate);
  early.engine.record(0, 0);
  early.run(early.engine.downbeat() / 2, mark);
  early.engine.stop();
  early.run(1024);
  const none = Math.max(...early.reports.map(({ frames }) => frames));
  early.engine.record(0, 0);
  const from = early.engine.downbeat();
  early.run(from - early.now + rate, (frame) => mark(frame - from));
  early.engine.stop();
  early.run(1024);
  const kept = early.got.findIndex((x) => x === 0);
  check(`${rate} Hz: Stop before the first beat leaves nothing, and after it keeps what is there`, none === 0 && kept >= rate && kept < rate + 256 && !early.engine.record(0, 0), `${none} and ${kept} frames`);
}

async function speed() {
  const { ms, samples } = await render(48000, 30, [{ tempo: 100 }, { mix: [-1, 0, 0, 0] }, { play: true }]);
  check('it is faster than it needs to be', ms < 15000 && loudest(samples) > 0.05, `30 s took ${ms.toFixed(0)} ms, ${(ms / 300).toFixed(1)} % of one core`);
}

// ───────── hands ─────────

const barMs = (60000 / FAST) * ABOUT.beats;
const taken = () => wait(() => !recording, barMs * (ABOUT.bars + ABOUT.countIn) + 4000);
const status = () => $('status').textContent;
const pressKey = (key, target = document.body, more = {}) => {
  target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ...more }));
  target.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, cancelable: true, key, ...more }));
};
const from = (name) => $('sources').querySelector(`[data-source=${name}]`);
function dial(id, ...values) {
  for (const value of values) setDial(id, value);
  $(id).dispatchEvent(new Event('change'));
}
function takeAllBack() {
  while (past.length) history(past, future, 'taken back');
  future = [];
  showButtons();
}

// A sound card that has just been opened, or stood still, may run faster for a moment. Then the page hears of a bar when it is over.
async function steady() {
  const { context: now } = await open();
  for (let calm = 0, tries = 0; calm < 4 && tries < 60; tries++) {
    const [clock, real] = [now.currentTime, performance.now()];
    await sleep(100);
    calm = Math.abs((now.currentTime - clock) * 1000 - (performance.now() - real)) < 30 ? calm + 1 : 0;
  }
}

async function onThePage() {
  let asked;
  let tracks = [];
  let refuse;
  const real = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: {
    getUserMedia: async (wanted) => {
      asked = wanted;
      if (refuse) throw new DOMException('no', refuse);
      const { context: now } = await open();
      const [tone, out] = [new OscillatorNode(now, { frequency: 330 }), new MediaStreamAudioDestinationNode(now, { channelCount: 1 })];
      tone.connect(out);
      tone.start();
      tracks = out.stream.getTracks();
      return out.stream;
    },
  } });

  const { node, volume, context: now } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  volume.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const samples = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(samples); return loudest(samples); };

  await steady();
  dial('tempo', 150, FAST);
  check('a drag of the tempo is one step', tape.tempo === FAST && past.length === 1, `${tape.tempo} bpm`);
  $('play').click();
  await wait(() => place !== null);
  dial('tempo', 120, 100);
  await sleep(500);
  const slow = await wait(() => loud() > 0.01) && playing && desk.frames() === Math.round((BEATS * 60 * deskRate) / 100);
  dial('tempo', FAST);
  await sleep(500);
  check('another tempo while it plays: it goes on', slow && playing && await wait(() => loud() > 0.01) && !status(), `level ${loud().toFixed(3)}`);
  $('play').click();
  await wait(() => place === null);
  await steady();
  past.length = 1;
  $('record').click();
  check('Record counts in', await wait(() => $('count').textContent === '1'), $('count').textContent);
  await wait(() => $('count').textContent === '');
  await wait(() => recording?.got > 1000);
  check('and shows what it hears', recording.got > 1000 && !$('head').hidden, `${recording.got} frames`);
  await taken();
  const melody = theMelody();
  const [a] = tape.takes;
  const off = a ? melody.reduce((most, x, n) => Math.max(most, Math.abs(x - a.samples[n])), 0) : 1;
  check('the melody is in the take to the frame', off < 1e-6 && loudest(melody) > 0.05, `at most ${off.toExponential(1)} apart, ${a?.samples.length} frames`);
  check('the take is chosen, is one step, and the beat goes on', tape.chosen === 0 && past.at(-1).name === 'Take A' && playing, past.at(-1).name);
  check('the tempo stays as it is now', $('tempo').disabled, $('tempo').title);

  from('microphone').click();
  $('record').click();
  await wait(() => recording?.got > 1000, barMs + 3000);
  $('record').click();
  await taken();
  const b = tape.takes[1];
  const plain = asked && ['echoCancellation', 'noiseSuppression', 'autoGainControl'].every((name) => asked.audio[name] === false);
  check('a microphone is recorded as it is, and Record again keeps what is there', b && loudest(b.samples) > 0.3 && b.samples.at(-1) === 0 && plain, `up to ${b && loudest(b.samples).toFixed(2)}`);
  check('and is given back', tracks.length && tracks.every(({ readyState }) => readyState === 'ended') && !playing, tracks.map(({ readyState }) => readyState).join());
  for (const [name, word] of [['NotAllowedError', 'not allowed'], ['NotFoundError', 'no microphone']]) {
    refuse = name;
    $('record').click();
    await wait(() => !recording);
    check(`${name} is said in plain words`, status().includes(word) && !playing && !tape.takes[2], status());
  }
  // The microphone is pulled out in the second bar. A track that the page stops itself says nothing, so the test says it.
  refuse = undefined;
  const before2 = past.length;
  $('record').click();
  await wait(() => recording?.got > desk.frames() / 4 + 1000, 2 * barMs + 3000);
  const [had, since] = [recording?.got ?? 0, performance.now()];
  tracks.forEach((track) => { track.stop(); track.dispatchEvent(new Event('ended')); });
  await taken();
  const [c2, took] = [tape.takes[2], performance.now() - since];
  const kept2 = c2 && loudest(c2.samples.subarray(0, had)) > 0.3 && c2.samples.at(-1) === 0;
  check('a microphone that goes away ends the take there, and what came before is kept', kept2 && took < 2 * barMs && !playing && past.length === before2 + 1, `${had} frames had come, it was over ${took.toFixed(0)} ms later (a bar is ${barMs.toFixed(0)} ms)`);
  check('and the page says so', status() === 'The microphone went away. Take C has what came before.', status());
  $('undo').click();
  from('melody').click();

  // Stop while it counts in, and at once.
  const steps = past.length;
  await steady();
  $('record').click();
  await wait(() => $('count').textContent === '2');
  $('play').click();
  await wait(() => !recording);
  check('Stop before the first beat leaves no take', !tape.takes[2] && past.length === steps && !playing, status());
  $('record').click();
  $('record').click();
  await sleep(600);
  check('Record and at once Stop is silence', !recording && !playing && loud() < 1e-4, `level ${loud().toFixed(5)}`);
  $('record').click();
  await wait(() => $('count').textContent === '1');
  $('record').click();
  $('record').click();
  await wait(() => recording && !recording.ends && recording.asked);
  check('Record, Stop and Record again records', recording && await wait(() => recording?.got > 1000, barMs + 3000), `${recording?.got} frames`);
  $('play').click();
  await wait(() => !recording);
  // The report of a Stop is heard a moment after it. A recording that has begun by then is another one.
  let begun = 0;
  $('undo').click();
  for (const ms of [0, 10, 20, 30, 45, 60]) {
    $('play').click();
    await sleep(300);
    $('play').click();
    await sleep(ms);
    $('record').click();
    await sleep(250);
    begun += recording && playing ? 1 : 0;
    $('record').click();
    await wait(() => !recording);
  }
  check('Record right after Stop is not ended by that Stop', begun === 6, `${begun} of 6 went on`);
  $('redo').click();
  check('three takes are there, and a fourth is not begun', tape.takes.every(Boolean) && (record(), !recording), status());

  // The mix.
  lanes[0].choose.click();
  check('a press chooses a take', tape.chosen === 0 && lanes[0].lane.classList.contains('chosen'), NAMES[tape.chosen]);
  const before3 = past.length;
  dial('beat', -30, OFF);
  dial('level', -10, OFF);
  check('each slider is one step', past.length === before3 + 2 && past.at(-1).name === 'Take, level', past.at(-1).name);
  $('play').click();
  await sleep(500);
  check('both turned down is silence', loud() < 1e-4, `level ${loud().toFixed(5)}`);
  dial('level', 0);
  check('the take alone is heard at once', await wait(() => loud() > 0.05), `level ${loud().toFixed(3)}`);
  const sung = await wavFile(24).arrayBuffer(); // the melody alone, for later: it is a file as well
  const saved = channelOf(new Uint8Array(sung), 1);
  const { most } = apart(saved, (n) => melody[n], deskRate);
  check('and is what Save writes', most < 1e-6, `at most ${most.toExponential(1)} apart`);
  dial('shift', 10, 20);
  const by = Math.round(deskRate / 50);
  const moved = channelOf(new Uint8Array(await wavFile(24).arrayBuffer()), 1);
  const risen = by + Math.ceil(deskRate * 0.003); // its sound rises over 3 ms where it begins now
  const { most: astray } = apart(moved, (n) => (n < by ? 0 : n < risen ? moved[n] : melody[n - by]), deskRate);
  check('later by 20 ms is later by 20 ms', astray < 1e-6, `${by} frames, at most ${astray.toExponential(1)} apart`);
  // On the audio thread as well: a take that rings all the way is silent once a round, for as long as it is late.
  const kept = tape;
  change({ ...tape, takes: tape.takes.with(0, { ...tape.takes[0], samples: new Float32Array(melody.length).fill(0.5), shift: 150 }) });
  check('and it is heard later too', await wait(() => loud() > 0.1) && await wait(() => { loud(); return loudest(samples.subarray(-2048)) < 1e-4; }, (melody.length / deskRate) * 1500), `level ${loud().toFixed(3)}`);
  change(kept);
  lanes[0].out.click();
  check('a take can be deleted', !tape.takes[0] && tape.chosen === 1, status());
  $('undo').click();
  check('and Undo brings it back as it was', tape.takes[0].samples === a.samples && tape.takes[0].shift === 20 && tape.chosen === 0 && await wait(() => loud() > 0.05), status());
  pressKey(' ', $('undo'));
  check('Space stops it, whatever has the focus', !playing && await wait(() => loud() < 1e-4 && $('head').hidden), `level ${loud().toFixed(5)}`);
  pressKey('b');
  check('B chooses the second', tape.chosen === 1, NAMES[tape.chosen]);
  lanes[2].out.click();
  await openFile(new File([sung], 'a.wav')); // a press on its button would open the browser's own window
  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, status());
  check('and the file from before is still the one', source === 'file' && file.name === 'a.wav', file.name);
  await steady();
  $('record').click();
  await taken();
  const c = tape.takes[2]?.samples ?? new Float32Array(1);
  check('a file is recorded to the frame', apart(c, (n) => melody[n], deskRate).most < 1e-6, `at most ${apart(c, (n) => melody[n], deskRate).most.toExponential(1)} apart`);
  file = { name: 'a.txt', data: new ArrayBuffer(20) };
  lanes[2].out.click();
  $('record').click();
  await wait(() => !recording);
  check('a file that is no sound is said so', status().includes('a.txt') && !playing, status());
  from('melody').click();
  const end = tape;
  takeAllBack();
  check('Undo goes all the way back', tape.takes.every((take) => !take) && tape.tempo === ABOUT.tempo[2] && !$('tempo').disabled && end.takes.some(Boolean), `${tape.tempo} bpm`);
  const unnamed = [...document.querySelectorAll('main button, main input:not([hidden])')].filter((one) => !one.ariaLabel && !one.textContent && !one.labels?.length);
  check('every control has a name', !unnamed.length, `${unnamed.length} without`);

  volume.disconnect();
  volume.connect(now.destination);
  if (real) Object.defineProperty(navigator, 'mediaDevices', real); else delete navigator.mediaDevices;
}

// The browser takes the sound away in the middle of a take.
async function aLockInATake() {
  dial('tempo', FAST);
  await steady();
  volumeOff();
  $('record').click();
  await wait(() => recording?.got > 1000, barMs + 3000);
  letGo();
  check('what was recorded before the sound was taken away is kept', loudest(tape.takes[0]?.samples ?? []) > 0.05 && !playing && !recording, status());
  check('and the page says why the take ends there', status() === 'The browser took the sound away. Take A has what came before.', status());
  $('play').click();
  check('and plays in a new context', await wait(() => place !== null), `${playing}`);
  check('which takes all that is there', !/refused/.test(status()), status());
  volumeOff();
  $('play').click();
  await sleep(400);
  takeAllBack();
}
const volumeOff = () => live?.volume.gain.setValueAtTime(0, 0);

async function checks() {
  checkOutline();
  takeAllBack();
  for (const rate of [44100, 48000]) await theEngine(rate);
  await speed();
  await onThePage();
  await aLockInATake();
  await stopWhileItStarts();
}

function restore() {
  if (playing) $('play').click();
  takeAllBack();
}
