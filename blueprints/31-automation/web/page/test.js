// The checks of the automation: first the engine alone, called as the worklet calls it, then hands on the real page.

const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
};
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const [LEVEL, CUTOFF, PAN, ECHO] = ['level', 'cutoff', 'pan', 'echo'].map((id) => PARAMS.findIndex((one) => one.id === id));
const point = (at, value, shape = 0) => ({ id: nextId++, at, value, shape });
// One value for each parameter from beginning to end, but for those that `more` gives points.
const steady = (more = {}, bpm = 120) => ({ tempo: bpm, curves: PARAMS.map(({ start }, n) => more[n] ?? [point(0, n === ECHO ? 0 : start)]) });
const framesOf = (tick, bpm, rate) => (tick / PPQ) * (60 / bpm) * rate;

async function machine(rate, what) {
  const engine = (await WebAssembly.instantiate(wasm)).instance.exports;
  engine.start(rate);
  const put = (next) => {
    const numbers = numbersOf(next);
    new Float64Array(engine.memory.buffer, engine.plan_room(numbers.length), numbers.length).set(numbers);
    return Boolean(engine.apply());
  };
  const lights = [];
  const run = (seconds) => {
    const out = new Float32Array(Math.ceil((seconds * rate) / 128) * 128);
    for (let at = 0; at < out.length; at += 128) {
      engine.render(128);
      out.set(new Float32Array(engine.memory.buffer, engine.output(0), 128), at);
      while (engine.next_light()) lights.push({ step: engine.light_step(), frame: engine.light_frame(), place: engine.place(), values: PARAMS.map((_, n) => engine.value(n)), held: PARAMS.map((_, n) => engine.held(n)) });
    }
    return out;
  };
  put(what);
  return { engine, put, run, lights };
}

async function theEngine(rate) {
  // What the page draws is what the engine says it plays.
  const example = await machine(rate, song);
  example.engine.play();
  example.run(4);
  const off = PARAMS.map(({ min, max }, n) => Math.max(...example.lights.map(({ place: at, values }) => {
    // The two drawn values around it: a jump lies between them.
    const spot = at * (TRACE - 1);
    const near = [Math.floor(spot), Math.ceil(spot)].map((i) => traces[n][Math.min(TRACE - 1, i)]);
    const slack = 0.004 * (max - min);
    return Math.max(0, Math.min(...near) - slack - values[n], values[n] - Math.max(...near) - slack);
  })));
  check(`${rate} Hz: what is played is what is drawn`, example.lights.length > 100 && off.every((x) => x === 0), `${example.lights.length} reports, ${off.map((x) => x.toFixed(3)).join(' ')} off`);

  for (const bpm of [120, 97]) {
    // The level goes up at a point in the second bar. Until its frame nothing is different, and behind it at once.
    const tick = BEATS * PPQ + 1.5 * PPQ;
    const [plain, raised] = await Promise.all([[point(0, -20)], [point(0, -20), point(tick, 0)]].map((points) => machine(rate, steady({ [LEVEL]: points }, bpm))));
    // A whole round of the loop and a second more.
    const [a, b] = [plain, raised].map((one) => { one.engine.play(); return one.run(framesOf(LENGTH, bpm, rate) / rate + 1); });
    const began = raised.lights[0].frame;
    const differs = a.findIndex((x, n) => Math.abs(x - b[n]) > 1e-6);
    const due = began + framesOf(tick, bpm, rate);
    check(`${rate} Hz, ${bpm} bpm: a point is heard on its frame`, differs >= due - 1 && differs < due + rate / 100, `due at ${due.toFixed(1)}, heard from ${differs}`);
    const turns = raised.lights.filter(({ place: at }, n) => n && at < raised.lights[n - 1].place);
    const round = framesOf(LENGTH, bpm, rate);
    check(`${rate} Hz, ${bpm} bpm: the loop is as long as its bars`, Math.abs(turns[0].frame - began - round) < rate / 25, `${turns[0].frame - began} frames, ${round.toFixed(0)} due`);
  }

  // A hand comes before the curve, which goes on underneath.
  const manual = await machine(rate, steady({ [CUTOFF]: [point(0, 200, 1), point(LENGTH - 1, 8000)] }));
  manual.engine.play();
  manual.run(1);
  manual.engine.hold(CUTOFF, 5000);
  manual.run(0.5);
  const under = manual.lights.at(-1);
  manual.engine.let_go(CUTOFF);
  manual.run(0.5);
  const after = manual.lights.at(-1);
  const due = 200 + after.place * (LENGTH / (LENGTH - 1)) * 7800;
  check(`${rate} Hz: a hand comes before the curve, and after it the curve is where it would have been`, Math.abs(under.values[CUTOFF] - 5000) < 60 && under.held[CUTOFF] && !after.held[CUTOFF] && Math.abs(after.values[CUTOFF] - due) < 80,
    `${under.values[CUTOFF].toFixed(0)}, then ${after.values[CUTOFF].toFixed(0)} of ${due.toFixed(0)} Hz`);

  // Refused, and nothing is different.
  const wrong = [
    steady({ [PAN]: [point(0, -1, 2), point(960, 1)] }),
    steady({ [LEVEL]: [point(960, 0), point(0, 0)] }),
    steady({ [CUTOFF]: [point(0, 1e6)] }),
  ].map((one) => manual.put(one));
  manual.run(0.2);
  check(`${rate} Hz: curves that cannot be are refused, and the old ones play on`, wrong.every((taken) => !taken) && manual.lights.at(-1).values[CUTOFF] > after.values[CUTOFF], wrong.join(' '));
  manual.engine.stop();
  const rest = manual.run(3);
  check(`${rate} Hz: Stop falls silent`, loudest(rest.subarray(2 * rate)) < 1e-3 && manual.lights.at(-1).step === -1, loudest(rest.subarray(2 * rate)).toFixed(5));
}

async function speed() {
  const many = { tempo: 120, curves: PARAMS.map(({ min, max }) => Array.from({ length: 128 }, (_, n) => point(30 * n, n % 2 ? min : max, 1))) };
  const { ms, samples } = await render(48000, 30, [{ plan: numbersOf(many), params: PARAMS.length }, { play: true }]);
  check('with 128 points in every lane it is faster than it needs to be', ms < 15000 && samples.some((x) => x !== 0), `30 s took ${ms.toFixed(0)} ms, ${(ms / 300).toFixed(1)} % of one core`);
}

// Save gives the second round of the loop, as the audio thread plays it.
async function theFile() {
  const rate = context?.sampleRate ?? 48000;
  const [left, right] = await wavSamples(await wavFile(32));
  const long = left.length;
  check('the file is the four bars', Math.abs(long - framesOf(LENGTH, song.tempo, rate)) <= 1 && right.some((x, n) => x !== left[n]), `${long} frames`);
  const { samples, lights } = await render(rate, (2 * long + 6000) / rate, [...first(), { play: true }]);
  checkLoop('the loop', left, samples, lights[0].frame + long);
  change({ ...song, tempo: 133 });
  steps.step('Tempo', own);
  check('its name says what it is', (await pressSave()).name === 'automation-4-bars-133bpm.wav', $('status').textContent);
  takeAllBack();
}

// The curves are in the address, and in the browser alone when they are too many for a link.
async function theAddress() {
  await checkAddress(keep, written, () => { change({ ...song, tempo: 87.5 }); steps.step('Tempo', own); },
    [[120], [120, 0, 0, 0], [120, 0, 0, 0, 0, 0], [120, -1, 0, 0, 0], [120, 1e-9, 0, 0, 0], [120, 999999999, 0, 0, 0], [NaN, 0, 0, 0, 0], [1, 0, 0, 0, 0], [120, 0, 1, 0, 1000000, 0, 0, 0]].map(numbersToText));
  const many = song.curves.map((_, n) => Array.from({ length: 128 }, (_, at) => ({ id: nextId++, at: at * 60, value: PARAMS[n].min + ((PARAMS[n].max - PARAMS[n].min) * (at % 7)) / 7.3, shape: 1 })));
  change({ ...song, curves: many });
  steps.step('Many points', own);
  const text = written();
  await sleep(500);
  check('curves that are too long for a link stay in the browser, and a reload has them', text.length > 2000 && location.hash === '#in-this-browser' && keep.find().text === text, `${text.length} characters, ${location.hash}`);
  takeAllBack();
}

// ───────── hands ─────────

const EDGE = 9; // the free pixels around a lane
const laneOf = (param) => lanes[param].lane.querySelector('.curve');
function placeOf(param, at, value) {
  const box = laneOf(param).getBoundingClientRect();
  return [box.x + EDGE + (at / LENGTH) * (box.width - 2 * EDGE), box.bottom - EDGE - scaleOf(PARAMS[param]).place(value) * (box.height - 2 * EDGE)];
}
function hand(param, type, ...places) {
  const host = laneOf(param);
  host.setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  const send = (name, [x, y]) => host.dispatchEvent(new PointerEvent(name, { bubbles: true, cancelable: true, pointerId: 7, pointerType: type, clientX: x, clientY: y }));
  send('pointerdown', places[0]);
  for (const place of places.slice(1)) send('pointermove', place);
  send('pointerup', places.at(-1));
}
const pressKey = (key, target = document.activeElement, more = {}) => {
  target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ...more }));
  target.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, cancelable: true, key, ...more }));
};
const same = (a, b) => String(numbersOf(a)) === String(numbersOf(b));

async function onThePage() {
  const example = song;
  const count = song.curves[CUTOFF].length;
  hand(CUTOFF, 'mouse', placeOf(CUTOFF, 1000, 3000), placeOf(CUTOFF, 1100, 2000), placeOf(CUTOFF, 1210, 1000));
  const made = pointOf(chosen);
  check('a press puts a point in, and the same hand moves it, on the grid', song.curves[CUTOFF].length === count + 1 && made.at === 1200 && Math.abs(made.value / 1000 - 1) < 0.05, `tick ${made.at}, ${made.value} Hz`);
  check('that is one step', steps.past.length === 1 && steps.past[0].name === 'Cutoff, new point', steps.past.map(({ name }) => name).join(', '));
  hand(CUTOFF, 'touch', placeOf(CUTOFF, 1200, made.value), placeOf(CUTOFF, 1440, made.value), placeOf(CUTOFF, 1680, 4000));
  check('a finger moves it', pointOf(chosen).at === 1680 && pointOf(chosen).id === made.id && steps.past.length === 2, `tick ${pointOf(chosen).at}`);
  hand(CUTOFF, 'mouse', placeOf(CUTOFF, 1680, pointOf(chosen).value));
  hand(CUTOFF, 'mouse', placeOf(CUTOFF, 1680, pointOf(chosen).value));
  check('two presses take it out', song.curves[CUTOFF].length === count && steps.past.at(-1).name === 'Cutoff, point taken out', steps.past.at(-1).name);
  while (steps.past.length) steps.undo();
  check('Undo goes all the way back', same(song, example) && $('undo').disabled && !$('redo').disabled, `${song.curves[CUTOFF].length} points`);

  // From a point to the next.
  const flat = [...traces[PAN]];
  hand(PAN, 'mouse', placeOf(PAN, 960, song.curves[PAN][1].value));
  const shapes = [...$('shapes').querySelectorAll('button')];
  check('the way to the next point is shown, and what cannot be is not offered', shapes[1].ariaPressed === 'true' && shapes[2].disabled && !shapes[0].disabled, shapes.map((one) => `${one.textContent}${one.disabled ? ' off' : ''}`).join(', '));
  shapes[0].click();
  const middle = Math.round((TRACE * 1500) / LENGTH);
  check('and can be changed', Math.abs(traces[PAN][middle] - song.curves[PAN][1].value) < 1e-6 && traces[PAN][middle] !== flat[middle] && steps.past.at(-1).name === 'Pan, hold', steps.past.at(-1).name);
  $('clear').click();
  check('a lane can be emptied, and then has one value', song.curves[PAN].length === 0 && traces[PAN].every((x) => x === PARAMS[PAN].start), `${traces[PAN][0]}`);
  takeAllBack();

  // The keyboard.
  laneOf(LEVEL).focus();
  pressKey('ArrowRight');
  pressKey('ArrowRight');
  const from = pointOf(chosen);
  pressKey('ArrowDown');
  pressKey('ArrowRight', undefined, { shiftKey: true });
  const to = pointOf(chosen);
  check('arrows choose a point and move it', from.id === to.id && to.value < from.value && to.at === from.at + PPQ / 4 && steps.past.length === 2, `${from.at}, ${from.value} dB to ${to.at}, ${to.value} dB`);
  pressKey('Delete');
  check('Delete takes it out', !song.curves[LEVEL].some(({ id }) => id === from.id), `${song.curves[LEVEL].length} points`);
  takeAllBack();

  setDial('tempo', 140);
  setDial('tempo', 150);
  $('tempo').dispatchEvent(new Event('change'));
  check('a drag of the tempo is one step', song.tempo === 150 && steps.past.length === 1, `${song.tempo} bpm`);
  takeAllBack();
  const knob = lanes[CUTOFF].lane.querySelector('input');
  check('at rest a knob stands where its curve begins', knob.getAttribute('aria-valuetext') === `${song.curves[CUTOFF][0].value} Hz`, knob.getAttribute('aria-valuetext'));
  const unnamed = [...document.querySelectorAll('main button, main input, main select, [role=application]')].filter((one) => !one.ariaLabel && !one.textContent && !one.labels?.length);
  check('every control has a name', !unnamed.length, `${unnamed.length} without`);
}
function takeAllBack() {
  while (steps.past.length) steps.undo();
  steps.swap();
}

async function whileItPlays() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const samples = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(samples); return loudest(samples); };
  const input = lanes[CUTOFF].lane.querySelector('input');
  input.setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  $('play').click();
  check('Play is heard', await wait(() => loud() > 0.02), loud().toFixed(3));
  const seen = new Set();
  await wait(() => { seen.add(input.value); return seen.size > 8; });
  check('and the knobs go with their curves', seen.size > 8, `${seen.size} places`);
  input.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  input.value = '0.9';
  input.dispatchEvent(new Event('input'));
  await sleep(300);
  check('a hand on a knob stays in its place, and the lane shows it', input.value === '0.9' && lanes[CUTOFF].lane.classList.contains('held'), input.getAttribute('aria-valuetext'));
  input.dispatchEvent(new Event('change'));
  check('let go, the knob goes with its curve again', await wait(() => input.value !== '0.9' && !lanes[CUTOFF].lane.classList.contains('held')), input.getAttribute('aria-valuetext'));
  // An arrow key has no hand that stays, so its value is held for a moment.
  input.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowUp' }));
  input.value = '0.95';
  input.dispatchEvent(new Event('input'));
  input.dispatchEvent(new Event('change'));
  // The engine's reports from before the key are still coming.
  const stays = new Set();
  await wait(() => { stays.add(input.value); }, 400);
  check('an arrow key on a knob is held for a moment, then the curve has it again', stays.size === 1 && stays.has('0.95') && await wait(() => input.value !== '0.95'), `${[...stays].join(' ')}, then ${Number(input.value).toFixed(2)}`);
  const was = song;
  change({ ...song, curves: song.curves.map((points, n) => (n === LEVEL ? [point(0, PARAMS[LEVEL].min)] : n === ECHO ? [point(0, 0)] : points)) });
  check('a curve that is changed while it plays is heard at once', await wait(() => loud() < 0.01, 3000), loud().toFixed(4));
  steps.step('Checks', was);
  $('undo').click();
  check('and Undo as well', await wait(() => loud() > 0.02), loud().toFixed(3));
  pressKey(' ', $('undo'));
  check('Space stops it, whatever has the focus, and the knobs go back', !playing && await wait(() => lit === -1 && loud() < 1e-3 && input.getAttribute('aria-valuetext') === `${song.curves[CUTOFF][0].value} Hz`), `${loud().toFixed(5)}, ${input.getAttribute('aria-valuetext')}`);
  node.disconnect(ear);
  node.connect(volume).connect(now.destination);
}

const mine = song; // what the page was opened with
async function checks() {
  takeAllBack();
  for (const rate of [44100, 48000]) await theEngine(rate);
  await speed();
  await theFile();
  await theAddress();
  await onThePage();
  await whileItPlays();
  await stopWhileItStarts();
}

function restore() {
  if (playing) $('play').click();
  takeAllBack();
  choose(null);
  if (mine !== own) change(mine);
}
