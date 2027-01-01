// The sampler's own checks.

const RATE = 48000;

// A tone as a WAV file of 32-bit floats, one channel.
function wavOf(title, hertz, seconds) {
  const samples = Float32Array.from({ length: seconds * RATE }, (_, n) => 0.25 * Math.sin((2 * Math.PI * hertz * n) / RATE));
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * samples.length, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, RATE, true);
  header.setUint32(28, 4 * RATE, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * samples.length, true);
  return Object.assign(new File([header, samples], title), { samples });
}

// What the page sends an engine that gets the open sound, and then these messages.
function messagesFor(...more) {
  const messages = [];
  hand({ node: { port: { postMessage: (message) => messages.push(message) } } });
  return [...messages, ...more];
}
const press1 = (key) => ({ tap: { down: key, velocity: 1 } });

const largestStep = (x) => x.reduce((most, now, n) => (n ? Math.max(most, Math.abs(now - x[n - 1])) : 0), 0);
function pitch(x) {
  const ups = [];
  for (let n = 1; n < x.length; n++) if (x[n - 1] < 0 && x[n] >= 0) ups.push(n - 1 + x[n - 1] / (x[n - 1] - x[n]));
  return (RATE * (ups.length - 1)) / (ups.at(-1) - ups[0]);
}

async function theSound() {
  await openFile(wavOf('tone.wav', 480, 1));
  const endless = Float32Array.from({ length: 6 * RATE }, (_, n) => 0.25 * Math.sin((2 * Math.PI * 480 * n) / RATE));
  // A loop set by hand, 37 frames beside a whole wave, with no fade.
  setPatch({ [LOOPING]: 1, [LOOP_START]: 20000, [LOOP_END]: 40037, [CROSSFADE]: 0 });
  const rough = await render(RATE, 6, messagesFor(press1(60)));
  const own = largestStep(endless);
  check('a loop at the wrong place clicks, and this proof hears it', largestStep(rough.samples) > 1.5 * own, `the largest step is ${largestStep(rough.samples).toFixed(4)}, the tone's own ${own.toFixed(4)}`);
  $('find').click();
  setDial('crossfade', 20);
  const smooth = await render(RATE, 6, messagesFor(press1(60)));
  const off = smooth.samples.reduce((most, x, n) => Math.max(most, Math.abs(x - endless[n])), 0);
  check('Find a smooth loop: six seconds of one second, as if it had no loop', patch[LOOP_END] === 40000 && off < 2e-4, `the end is at frame ${patch[LOOP_END]}, it differs by ${off.toExponential(1)} at most`);

  for (const [key, wanted] of [[72, 960], [53, 480 * 2 ** (-7 / 12)]]) {
    const { samples } = await render(RATE, 2, messagesFor(press1(key)));
    const hertz = pitch(samples.subarray(4000));
    check(`${noteName(key)} has its pitch`, Math.abs(hertz / wanted - 1) < 2e-4, `${hertz.toFixed(2)} Hz of ${wanted.toFixed(2)}`);
  }
  const { ms } = await render(RATE, 15, messagesFor(...Array.from({ length: 12 }, (_, n) => press1(48 + 3 * n))));
  check('twelve keys are far faster than they need to be', ms < 5000, `15 s took ${ms.toFixed(0)} ms, ${(ms / 150).toFixed(2)} % of one core`);
}

async function until(what, ms = 4000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
const type = (kind, key) => document.body.dispatchEvent(new KeyboardEvent(kind, { bubbles: true, cancelable: true, key, code: `Key${key.toUpperCase()}` }));
function touch(kind, target, x, y, id = 1) {
  target.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: id, pointerType: 'mouse', clientX: x, clientY: y }));
}
// The keys as Glyphwork lays them, from the lowest to the highest.
const drawnKeys = () => [...$('keyboard').querySelectorAll('b')];
const middleOf = (key) => {
  const box = drawnKeys()[key - KEYS.low].getBoundingClientRect();
  return [box.left + box.width / 2, box.bottom - 10];
};
const lights = () => drawnKeys().flatMap((one, n) => (one.classList.contains('lit') ? [KEYS.low + n] : [])).join(' ');

async function thePage() {
  // A made-up pointer cannot be captured. The keys ask whether theirs is.
  const keys = drawnKeys()[0].parentElement;
  const held = new Set();
  keys.setPointerCapture = (id) => held.add(id);
  keys.hasPointerCapture = (id) => held.has(id);
  await openFile(new File(['ID3 not a sound this app reads'], 'song.mp3'));
  check('a file it cannot read is refused, and the sound stays', $('status').textContent.includes('song.mp3: not a WAV or AIFF file') && name === 'tone.wav', $('status').textContent);
  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  await checkDropped();

  keys.scrollIntoView({ block: 'center' });
  const [white, black] = [60, 61].map((key) => drawnKeys()[key - KEYS.low].getBoundingClientRect().width);
  check('the keys are wide enough for a finger', white >= 40 && black >= 30, `white ${white.toFixed(0)}, black ${black.toFixed(0)} pixels`);
  touch('pointerdown', keys, ...middleOf(60));
  touch('pointerdown', keys, ...middleOf(64), 2);
  const two = lights();
  touch('pointermove', keys, ...middleOf(62));
  const slid = lights();
  touch('pointerup', keys, ...middleOf(62));
  touch('pointerup', keys, ...middleOf(64), 2);
  check('two fingers hold two keys, and one can slide', two === '60 64' && slid === '62 64' && lights() === '', `${two}, then ${slid}, then none`);
  type('keydown', 'a');
  type('keydown', 'd');
  const typedKeys = lights();
  type('keyup', 'a');
  type('keyup', 'd');
  check('the computer’s keys play too', typedKeys === '60 64' && lights() === '', typedKeys);

  // The wave, by hand.
  const box = canvas.getBoundingClientRect();
  const x = (frame) => box.left + (frame / frames) * box.width;
  const each = frames / box.width;
  const handle = (title) => document.querySelector(`#wave [role=slider][aria-label="${title}"]`);
  const begins = handle('Loop from');
  begins.setPointerCapture = () => {};
  touch('pointerdown', begins, x(patch[LOOP_START]) + 4, box.bottom - 20);
  touch('pointermove', begins, x(30000) + 4, box.bottom - 20);
  touch('pointerup', begins, x(30000) + 4, box.bottom - 20);
  check('the beginning of the loop can be dragged', Math.abs(patch[LOOP_START] - 30000) <= each + 1, `to ${$('loopStart').value} s`);
  const [was, before] = [patch[LOOP_START], steps.past.length];
  begins.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'ArrowRight' }));
  check('and moved with an arrow, one step for Undo', patch[LOOP_START] === was + 480 && steps.past.length === before + 1 && begins.ariaValueText === `${$('loopStart').value} seconds`, begins.ariaValueText);
  $('end').value = '0.7';
  $('end').dispatchEvent(new Event('change'));
  check('a place can be typed, and the loop stays inside', patch[END] === 33600 && patch[LOOP_END] === 33600, `the loop ends at ${$('loopEnd').value} s`);

  $('sounds').children[1].click();
  $('play').click();
  const seen = new Set();
  for (let n = 0; n < 250; n++) {
    await sleep(10);
    if (lights()) seen.add(lights());
  }
  check('the tune plays, and its keys are shown', playing && seen.size >= 3 && [...seen][0].split(' ').length >= 2, [...seen].slice(0, 4).join(', then '));
  $('play').click();
  check('and stops', await until(() => lights() === ''), 'no key is down');
}

// Another sound does not cost anybody the settings of this one.
async function itsOwnSettings() {
  const press = (title) => [...$('sounds').children].find((button) => button.textContent === title).click();
  const seen = () => [...['start', 'end', 'loopStart', 'loopEnd', 'crossfade', 'attack', 'release', 'tune', 'root'].map((id) => $(id).value), $('loop').ariaPressed].join(' ');
  const heard = async () => (await render(RATE, 3, messagesFor(press1(64)))).samples;
  const same = (a, b) => a.every((x, n) => x === b[n]);
  const file = wavOf('mine.wav', 330, 1);
  const lost = [];
  for (const [title, take] of [['Reed', () => press('Reed')], ['mine.wav', () => openFile(file)]]) {
    await take();
    const [fresh, freshHeard] = [seen(), await heard()];
    setDial('attack', 90);
    setDial('tune', 40);
    $('start').value = '0.2';
    $('start').dispatchEvent(new Event('change'));
    $('loop').click();
    const [own, ownHeard] = [seen(), await heard()];
    press('Bell');
    const between = seen();
    await take();
    const [back, backHeard] = [seen(), await heard()];
    if (own === fresh || same(freshHeard, ownHeard) || between === own || back !== own || !same(ownHeard, backHeard) || name !== title) {
      lost.push(`${title}: ${back}, and it was ${own}`);
    }
  }
  check('a sound that comes back has the settings you gave it, a file too', !lost.length, lost.join('; ') || `${seen()}; ${$('status').textContent}`);
}

async function takenBack() {
  const press = (title) => [...$('sounds').children].find((button) => button.textContent === title).click();
  const type = (id, value) => { $(id).value = value; $(id).dispatchEvent(new Event('change')); };
  // A slider is moved in three places and let go: one step.
  const slide = (id, value) => {
    for (const part of [0.3, 0.6, 1]) {
      $(id).value = value * part;
      $(id).dispatchEvent(new Event('input', { bubbles: true }));
    }
    $(id).dispatchEvent(new Event('change', { bubbles: true }));
  };
  const state = () => `${patch}|${[...document.querySelectorAll('.machine input:not(#volume), .machine select')].map((one) => one.value)}|${$('loop').ariaPressed}`;
  press('Bell');
  const loop = patch[LOOPING] ? 'Loop off' : 'Loop on';
  await checkSteps(steps, [['Fade in', () => slide('attack', 200)], [loop, () => $('loop').click()], ['Start', () => type('start', '0.1')], ['Its own key', () => type('root', '50')]], state);
  // Each sound has its own steps.
  slide('attack', 300);
  const mine = steps.past.length;
  press('Reed');
  const others = steps.past.length;
  press('Bell');
  check('another sound has its own steps, and these are there again', mine > 0 && steps.past.length === mine && steps.past.at(-1).name === 'Fade in' && others !== mine, `${mine}, then ${others}, then ${steps.past.length}`);
}

async function checks() {
  $('volume').value = 0;
  setLevel();
  await theSound();
  await thePage();
  await itsOwnSettings();
  await takenBack();
  await stopWhileItStarts();
}

const restore = () => {};
