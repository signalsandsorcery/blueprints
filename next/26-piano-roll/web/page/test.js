// The piano roll's own checks: the engine without a loudspeaker, then hands on the real page.

const peak = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const onset = (samples, from = 0) => samples.findIndex((x, n) => n >= from && Math.abs(x) > 1e-4);
const same = (a, b) => a.every((note, n) => Object.keys(note).every((name) => note[name] === b[n]?.[name])) && a.length === b.length;
const newest = () => notes().reduce((a, b) => (a.id > b.id ? a : b));
const takeAllBack = () => { while (stepName('undo')) history('undo'); };
const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; !what() && performance.now() < end;) await sleep(20);
  return Boolean(what());
};

async function theEngine(rate) {
  const played = await render(rate, 2, [{ plan: plan() }, { play: true }]);
  // Play begins a hundredth of a second ahead, and the page is told the frame.
  const [begun] = played.lights;
  const at = onset(played.samples) - begun.frame;
  check(`${rate} Hz: Play begins with the first notes`, begun.at === 0 && at >= 0 && at < rate / 500, `told frame ${begun.frame}, sound ${at} frames later`);

  // One note alone, on the third beat of 120 bpm: a second after the beginning.
  choose(notes().map(({ id }) => id));
  edit(desk.remove);
  desk.set_tempo(120);
  desk.add(2 * PPQ, PPQ, 60, 100);
  const one = await render(rate, 4, [{ plan: plan() }, { loop: false }, { play: 0 }]);
  const heard = onset(one.samples) - one.lights[0].frame;
  check(`${rate} Hz: a note is heard where it is drawn`, heard >= rate && heard < rate * 1.002, `drawn at frame ${rate}, heard from ${heard}`);
  check(`${rate} Hz: at the end it is silent, and says so`, peak(one.samples.subarray(rate * 3)) < 1e-4 && one.lights.at(-1).step === -1, `level ${peak(one.samples.subarray(rate * 3)).toFixed(5)}`);
  takeAllBack();
}

async function speed() {
  const { ms } = await render(48000, 60, [{ plan: plan() }, { loop: true }, { play: 0 }]);
  check('it is far faster than it needs to be', ms < 15000, `60 s took ${ms.toFixed(0)} ms, ${(ms / 600).toFixed(2)} % of one core`);
}

const host = $('roll');
function key(name, more) {
  host.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: name, ...more }));
  host.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, cancelable: true, key: name, ...more }));
}
// A mouse on the notes: places in pixels from the left end of the first bar and the top of the grid.
function mouse(...places) {
  const box = host.getBoundingClientRect();
  const send = (type, [x, y]) => host.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, pointerType: 'mouse', clientX: box.left + 46 + x, clientY: box.top + 24 + y }));
  send('pointerdown', places[0]);
  for (const place of places.slice(1)) send('pointermove', place);
  send('pointerup', places.at(-1));
}

async function hands() {
  host.setPointerCapture = () => {}; // A made-up pointer cannot be captured.
  $('all').click();
  const before = notes();
  // Between two of the example's notes, wherever that is on this screen: the first press that draws.
  let at;
  for (let y = 60; y < 300 && !at; y += 15) {
    mouse([170, y]);
    if (notes().length > before.length) at = [170, y];
  }
  const drawn = newest();
  check('a press draws a note on the grid', Boolean(at) && drawn.start % gridTicks() === 0 && drawn.length === gridTicks(), `key ${drawn.key} at tick ${drawn.start}`);
  check('and it is the one that is chosen', chosen.length === 1 && chosen[0] === drawn.id, `${chosen}`);
  mouse(at, [at[0] + 20, at[1]], [at[0] + 60, at[1] - 40]);
  const moved = notes().find(({ id }) => id === drawn.id);
  check('a drag moves it, on the grid', moved.start > drawn.start && moved.start % gridTicks() === 0 && moved.key > drawn.key && moved.length === drawn.length, `key ${moved.key} at tick ${moved.start}`);
  check('and is one step', stepName('undo') === 'Move' && desk.undo() && stepName('undo') === 'Add', stepName('undo'));
  changed();

  key('ArrowUp');
  key('ArrowRight', { shiftKey: true });
  key('ArrowUp', { shiftKey: true });
  const keyed = notes().find(({ id }) => id === drawn.id);
  check('arrows move it, and with Shift change its length and velocity', keyed.key === drawn.key + 1 && keyed.length === 2 * drawn.length && keyed.velocity === drawn.velocity + 4, JSON.stringify(keyed));
  key('Delete');
  check('Delete takes it out', same(notes(), before), `${notes().length} notes`);
  takeAllBack();
  check('and Undo brings everything back', same(notes(), before) && $('undo').disabled, `${notes().length} notes`);

  setDial('tempo', 90);
  setDial('tempo', 80);
  $('tempo').dispatchEvent(new Event('change'));
  check('a drag of the tempo is one step', desk.tempo() === 80 && desk.undo() && !stepName('undo'), `${desk.tempo()} bpm again`);
  changed();
  make(() => desk.add(0, gridTicks(), 100, 100));
  setDial('tempo', 90);
  history('undo');
  setDial('tempo', 80);
  check('and with Undo in the middle of it, it takes back nothing else', desk.tempo() === 80 && notes().length === before.length + 1, `${notes().length} notes`);
  $('tempo').dispatchEvent(new Event('change'));
  takeAllBack();
}

async function whileItPlays() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const wave = new Float32Array(ear.fftSize);
  const level = () => { ear.getFloatTimeDomainData(wave); return peak(wave); };

  $('play').click();
  check('Play is heard', await wait(() => level() > 0.02), `level ${level().toFixed(3)}`);
  check('and the page follows it', await wait(() => place?.at > PPQ), `tick ${place?.at}`);
  choose(notes().map(({ id }) => id));
  edit(desk.remove);
  check('notes that go while they sound end', await wait(() => level() < 1e-4, 3000), `level ${level().toFixed(5)}`);
  history('undo');
  check('and are heard again when they come back', await wait(() => level() > 0.02), `level ${level().toFixed(3)}`);
  $('play').click();
  await sleep(10);
  $('play').click();
  await sleep(700);
  check('Stop and at once Play plays on', playing && place && level() > 1e-3, `playing ${playing}, level ${level().toFixed(3)}`);
  $('play').click();
  check('Stop is silence', await wait(() => level() < 1e-4, 3000), `level ${level().toFixed(5)}`);
  tap(60);
  await wait(() => level() > 0.02);
  const pressed = level();
  tap(null);
  check('a key at the side sounds while it is held', pressed > 0.02 && await wait(() => level() < 1e-4, 3000), `level ${pressed.toFixed(3)}, then ${level().toFixed(5)}`);
  node.disconnect(ear);
  node.connect(volume).connect(now.destination);
}

async function checks() {
  takeAllBack();
  for (const rate of [44100, 48000]) await theEngine(rate);
  await speed();
  await hands();
  await whileItPlays();
  await stopWhileItStarts();
}

function restore() {
  takeAllBack();
  choose([]);
}
