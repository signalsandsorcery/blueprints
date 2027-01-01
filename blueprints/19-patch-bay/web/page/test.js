// The patch bay's own checks: first the engine alone, called as the worklet calls it, then hands on the real page.

const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
};
const jump = (samples) => samples.reduce((most, x, n) => (n ? Math.max(most, Math.abs(x - samples[n - 1])) : 0), 0);
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const same = (a, b) => a.length === b.length && a.every((x, n) => x === b[n]);

// An engine of its own at `rate` that plays `patch`.
async function machine(rate, start) {
  const engine = (await WebAssembly.instantiate(wasm)).instance.exports;
  engine.start(rate);
  const call = (what, said) => {
    const bytes = new TextEncoder().encode(said);
    const room = engine.text_room(bytes.length);
    new Uint8Array(engine.memory.buffer, room, bytes.length).set(bytes);
    return Boolean(engine[what]());
  };
  const lights = [];
  let last = 0;
  let step = 0;
  const run = (seconds) => {
    const out = new Float32Array(Math.ceil((seconds * rate) / 128) * 128);
    for (let at = 0; at < out.length; at += 128) {
      engine.turn();
      engine.render(128);
      out.set(new Float32Array(engine.memory.buffer, engine.output(0), 128), at);
      while (engine.next_light()) lights.push({ step: engine.light_step(), frame: engine.light_frame() });
    }
    // The largest step from a sample to the next, also from the run before to this one: a change is heard from its first sample on.
    step = Math.max(Math.abs(out[0] - last), jump(out));
    last = out.at(-1);
    return out;
  };
  const tell = (...lines) => lines.every((line) => call('tell', line));
  call('take_over', start);
  return { engine, call, run, tell, lights, step: () => step };
}

const TONE = 'osc1 pitch=110 shape=sine level=0.25\n';
const STEP = 2 * Math.PI * 110 * 0.25; // the steepest place of that tone, for a second

async function theEngine(rate) {
  // How steep a tone is that fades in 5 ms: its own slope and the fade's. A cut would be a step of up to 0.25.
  const soft = (1.5 * (STEP + 0.25 / 0.005)) / rate;
  const tone = await machine(rate, `${TONE}osc1 > out\n`);
  tone.run(0.5);
  let steepest = 0;
  let quiet = 0;
  let loud = 1;
  // At another place of the wave each time.
  for (let n = 0; n < 12; n++) {
    tone.tell('osc1 x out');
    const off = tone.run(0.0531);
    steepest = Math.max(steepest, tone.step());
    tone.tell('osc1 > out');
    const on = tone.run(0.0517);
    steepest = Math.max(steepest, tone.step());
    quiet = Math.max(quiet, loudest(off.subarray(off.length / 2)));
    loud = Math.min(loud, loudest(on.subarray(on.length / 2)));
  }
  check(`${rate} Hz: a cable that is pulled and put in again does not click`, steepest < soft && quiet === 0 && loud > 0.15, `the largest step is ${steepest.toFixed(4)}, a cut would be up to ${(0.25 * 0.8).toFixed(2)}`);

  // An order that is turned round, while it sounds.
  const chain = await machine(rate, `${TONE}filter1 cutoff=2000\necho1 time=0.1 feedback=0.3 mix=0.5\nosc1 > filter1\nfilter1 > echo1\necho1 > out\n`);
  chain.run(1);
  const turned = chain.tell('osc1 x filter1', 'filter1 x echo1', 'echo1 x out', 'osc1 > echo1', 'echo1 > filter1', 'filter1 > out');
  const after = chain.run(0.5);
  const seam = chain.step();
  check(`${rate} Hz: filter and echo change places without a click, and it plays on`, turned && seam < 2 * soft && loudest(after.subarray(after.length / 2)) > 0.05, `the largest step is ${seam.toFixed(4)}`);

  // An echo rings on when its input is gone.
  const ring = await machine(rate, `${TONE}echo1 time=0.25 feedback=0.7 mix=1\nosc1 > echo1\necho1 > out\n`);
  ring.run(1);
  ring.tell('osc1 x echo1');
  const rest = ring.run(1);
  const [early, late] = [rest.subarray(0, rest.length / 4), rest.subarray((3 * rest.length) / 4)].map(loudest);
  check(`${rate} Hz: an echo rings on when its input is gone, and dies away`, late > 0.01 && late < 0.6 * early, `level ${early.toFixed(3)}, then ${late.toFixed(3)}`);

  // What does not change is not touched, to the last bit.
  const [plain, busy] = [await machine(rate, DEMO), await machine(rate, DEMO)];
  const alone = plain.run(2);
  const parts = [];
  for (const line of ['add osc', 'add echo', 'osc3 > echo2', 'osc3 pitch=300', 'osc3 x echo2', 'remove osc3', '']) {
    if (line) busy.tell(line); else busy.call('take_over', DEMO);
    parts.push(...busy.run(0.25));
  }
  check(`${rate} Hz: work on other modules, and Undo, leave the sound as it was, bit for bit`, same(alone.subarray(0, parts.length), parts) && loudest(alone) > 0.1, `${parts.length} samples`);

  // Knobs glide, wherever the wave is when they are turned.
  const turns = ['level=1', 'pan=1', 'pan=0', 'level=0.1', 'level=1', 'pan=1', 'pan=0', 'level=0.1'].map((knob) => {
    tone.tell(`osc1 ${knob}`);
    tone.run(0.0531);
    return tone.step();
  });
  check(`${rate} Hz: a knob that jumps is heard as a glide`, Math.max(...turns) < (1.5 * (4 * STEP + 1 / 0.02)) / rate, `the largest step is ${Math.max(...turns).toFixed(4)}`);

  const full = await machine(rate, `${Array.from({ length: 8 }, (_, n) => `osc${n + 1} pitch=${50 + n} shape=saw level=1\nosc${n + 1} > out`).join('\n')}\n`);
  check(`${rate} Hz: eight loud tones at once stay below -2.9 dB`, loudest(full.run(1)) < 10 ** (-2.9 / 20), loudest(full.run(0.5)).toFixed(3));
  const wrong = plain.lights.filter(({ step: beat, frame }, n) => beat !== n % 4 || Math.abs(frame - (n * rate) / 2) > 1);
  check(`${rate} Hz: four lights in a bar of two seconds`, plain.lights.length >= 4 && !wrong.length, plain.lights.map(({ frame }) => frame).join(' '));
}

async function speed() {
  const more = Array.from({ length: 9 }, (_, n) => `osc${n + 3} pitch=${100 + 7 * n} beat=${n}\nfilter${n + 2}\necho${n + 2}\nosc${n + 3} > filter${n + 2}\nfilter${n + 2} > echo${n + 2}\necho${n + 2} > out`).join('\n');
  const { ms, samples } = await render(48000, 20, [{ patch: `${DEMO}${more}\n` }]);
  check('a bay with 32 modules is faster than it needs to be', ms < 15000 && samples.some((x) => x !== 0), `20 s took ${ms.toFixed(0)} ms, ${(ms / 200).toFixed(1)} % of one core`);
}

// ───────── hands ─────────

const middle = (one) => { const box = one.getBoundingClientRect(); return [box.x + box.width / 2, box.y + box.height / 2]; };
// A pointer that goes from a socket to a place on the screen, over some points between, and lets go there.
function drag(from, to, type = 'mouse') {
  const [a, b] = [middle(from), to];
  const point = (name, target, [x, y]) => target.dispatchEvent(new PointerEvent(name, { bubbles: true, cancelable: true, pointerId: 7, pointerType: type, clientX: x, clientY: y }));
  point('pointerdown', from, a);
  for (const part of [0.1, 0.5, 1]) point('pointermove', document, [a[0] + part * (b[0] - a[0]), a[1] + part * (b[1] - a[1])]);
  const seen = { status: $('status').textContent, held: Boolean($('cables').querySelector('.held')) };
  point('pointerup', document, b);
  return seen;
}
const cables = () => patch.cables.map((cable) => cable.join(' > ')).join(', ');
const pressKey = (key, more = {}, target = document.activeElement) => target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ...more }));

async function hands() {
  const demo = 'osc1 > filter1, filter1 > out, osc2 > echo1, echo1 > out';
  check('the page begins with the example', cables() === demo && $('cables').querySelectorAll('.seen').length === 4, cables());
  $('bay').scrollIntoView();

  const seen = drag(socketOf('osc2', 'out'), middle(cards.get('filter1').card));
  check('a cable is drawn from the hand, and goes in where it is let go', seen.held && joined('osc2', 'filter1') && !$('cables').querySelector('.held'), $('status').textContent);
  const why = drag(socketOf('echo1', 'out'), middle(cards.get('osc1').card));
  check('over a module that cannot take it, the page says why, and lets nothing in', why.status === 'Oscillator 1 has no input.' && patch.cables.length === 5, why.status);
  drag(socketOf('filter1', 'out'), middle(cards.get('echo1').card));
  const round = drag(socketOf('echo1', 'out'), middle(cards.get('filter1').card));
  check('a circle is refused with the way round', /circle: (Echo 1 > Filter 1 > Echo 1|Filter 1 > Echo 1 > Filter 1)\. /.test(round.status) && patch.cables.length === 6, round.status);

  // Out of filter1 comes what was put in last: osc2.
  const steps = past.length;
  drag(socketOf('filter1', 'in'), middle(cards.get('out').card));
  check('a cable pulled out of an input goes into another, as one step', joined('osc2', 'out') && !joined('osc2', 'filter1') && past.length === steps + 1, $('status').textContent);
  const box = $('bay').getBoundingClientRect();
  drag(socketOf('out', 'in'), [box.right - 5, box.bottom - 5], 'touch');
  check('and let go over nothing, it is gone', !joined('osc2', 'out') && patch.cables.length === 5, $('status').textContent);
  $('cables').querySelector('[data-cable="filter1 > echo1"] .hit').dispatchEvent(new MouseEvent('click', { bubbles: true }));
  check('a press on a cable pulls it out', cables() === demo, cables());
  drag(socketOf('osc1', 'out'), middle(cards.get('filter1').card));
  check('a cable that is there already is said to be', cables() === demo && $('status').textContent === 'Oscillator 1 goes to Filter 1 already.', $('status').textContent);

  // The keyboard. Enter on a button is a click.
  await sleep(20);
  socketOf('osc1', 'out').focus();
  document.activeElement.click();
  const chosen = socketOf('osc1', 'out').ariaPressed === 'true' && $('bay').classList.contains('holding');
  socketOf('echo1', 'in').click();
  check('two presses, a socket and the other, join them', chosen && joined('osc1', 'echo1') && !held, $('status').textContent);
  socketOf('echo1', 'in').click();
  socketOf('osc1', 'out').click();
  check('and once more pull it out', cables() === demo, $('status').textContent);
  socketOf('osc1', 'out').click();
  pressKey('Escape');
  check('Escape lets go', !held && !$('bay').classList.contains('holding') && cables() === demo, `held ${held}`);

  // Modules.
  $('osc').querySelector('.add').click();
  check('a new module is there, and its socket has the focus', patch.modules.has('osc3') && document.activeElement === socketOf('osc3', 'out') && [...$('osc').querySelectorAll('.module')].map((one) => one.dataset.name).join() === 'osc1,osc2,osc3', $('status').textContent);
  cards.get('osc1').card.querySelector('.away').click();
  check('a module goes with its cables', !patch.modules.has('osc1') && cables() === 'filter1 > out, osc2 > echo1, echo1 > out', cables());
  $('undo').click();
  check('and Undo brings both back', cables() === demo && patch.modules.has('osc1') && [...$('osc').querySelectorAll('.module')][0].dataset.name === 'osc1', $('status').textContent);

  // Knobs.
  const knob = cards.get('filter1').card.querySelector('input');
  const count = past.length;
  for (const place of ['0.7', '0.8', '0.9']) { knob.value = place; knob.dispatchEvent(new Event('input')); }
  knob.dispatchEvent(new Event('change'));
  const cutoff = patch.modules.get('filter1')[0];
  check('a turn of a knob is one step', cutoff > 5000 && past.length === count + 1 && knob.getAttribute('aria-valuetext') === `${cutoff / 1000}k Hz`, `${cutoff} Hz`);
  $('undo').click();
  check('and is taken back', patch.modules.get('filter1')[0] === 700 && knob.getAttribute('aria-valuetext') === '700 Hz', knob.getAttribute('aria-valuetext'));
  pressKey('z', { ctrlKey: true, shiftKey: true }, document.body);
  check('Ctrl+Shift+Z does it again', patch.modules.get('filter1')[0] === cutoff, `${patch.modules.get('filter1')[0]} Hz`);
  const list = cards.get('osc1').card.querySelector('select');
  list.value = 'pulse';
  list.dispatchEvent(new Event('change'));
  check('a choice is a step of its own', patchText().includes('osc1 pitch=55 shape=pulse') && past.at(-1).name === 'Oscillator 1, shape', past.at(-1).name);
  check('the page keeps the patch for the next visit', store.get() === patchText(), `${patchText().length} letters`);

  $('again').click();
  check('Start again brings the example, and is a step as well', patchText() === DEMO && $('again').disabled && !$('undo').disabled, past.at(-1).name);
  const unnamed = [...$('bay').querySelectorAll('button, input, select')].filter((one) => !one.ariaLabel && !one.textContent);
  check('every control has a name', !unnamed.length, `${unnamed.length} without`);
  check('a socket says where its cables go', socketOf('filter1', 'out').ariaLabel === 'Filter 1, output, to Out' && socketOf('out', 'in').ariaLabel === 'Out, input, from Filter 1, Echo 1', socketOf('out', 'in').ariaLabel);
}

async function whileItPlays() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  volume.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const samples = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(samples); return loudest(samples); };
  check('before Play it is silent', loud() < 1e-4, loud().toFixed(5));
  $('play').click();
  check('Play is heard', await wait(() => loud() > 0.05), loud().toFixed(3));
  check('and the lamp of an oscillator flashes with its hits', await wait(() => cards.get('osc1').lamp.style.opacity > 0.8) && await wait(() => cards.get('osc1').lamp.style.opacity < 0.2), cards.get('osc1').lamp.style.opacity);
  pull('filter1', 'out');
  pull('osc2', 'echo1');
  check('with no cable to the way out it falls silent, when the echo is over', await wait(() => loud() < 1e-3, 9000), loud().toFixed(5));
  $('undo').click();
  $('undo').click();
  check('Undo is heard', await wait(() => loud() > 0.05), loud().toFixed(3));
  pressKey(' ', {}, socketOf('osc1', 'out'));
  check('Space stops it, whatever has the focus', !playing && !held && await wait(() => now.state === 'suspended'), now.state);
  join('osc1', 'out');
  await sleep(100);
  check('a change while it is stopped stays silent', now.state === 'suspended' && !playing, now.state);
  pressKey(' ', {}, document.body);
  check('and Play goes on', await wait(() => now.state === 'running' && loud() > 0.05), loud().toFixed(3));
  $('play').click();
  $('undo').click();
  volume.disconnect();
  volume.connect(live.ear);
  volume.connect(now.destination);
  await sleep(300);
}

// Save gives the first four bars of the patch, as the audio thread plays them.
async function theFile() {
  change('Test', 'osc1 pitch=333');
  const rate = context?.sampleRate ?? 48000;
  const [left, right] = await wavSamples(await wavFile(32));
  check('the file is four bars', left.length === 8 * rate && right.length === left.length && loudest(left) > 0.01, `${left.length} frames, the loudest is ${loudest(left).toFixed(3)}`);
  const { samples } = await render(rate, 8, first());
  const apart = (late) => { let most = 0; for (let n = 0; n < left.length - 1; n++) most = Math.max(most, Math.abs(left[n] - samples[n + late])); return most; };
  check('the file is what is heard, sample for sample', apart(0) === 0, `${apart(0)} off`);
  check('one frame late would be noticed', apart(1) > 1e-3, `${apart(1).toFixed(4)} off`);
  const { name } = await pressSave();
  check('its name says what it is', name === 'patch-bay-4-bars.wav', name);
  takeOver(DEMO);
  past = [];
  future = [];
}

let mine; // the patch that was here before the checks
async function checks() {
  mine = patchText();
  takeOver(DEMO);
  past = [];
  future = [];
  for (const rate of [44100, 48000]) await theEngine(rate);
  await theFile();
  await speed();
  await hands();
  await whileItPlays();
  await stopWhileItStarts(undefined, undefined, true);
}

function restore() {
  if (playing) $('play').click();
  takeOver(mine);
  past = [];
  future = [];
  showSteps();
}
