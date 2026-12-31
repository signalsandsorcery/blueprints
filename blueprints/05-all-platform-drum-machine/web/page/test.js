// The drum machine's own checks.

const PPQ = 26880; // ticks in a quarter note, as `procession` counts them
const stepAt = (pad, step) => $('grid').querySelectorAll('.cells')[pad].children[step];
function pressStep(pad, step) {
  board.focus(pad, step);
  stepAt(pad, step).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
}
function setGrid({ meter, tempo, swing, steps }) {
  $('meter').querySelector(`[data-meter="${meter}"]`).click();
  setDial('tempo', tempo);
  setDial('swing', swing);
  $('clear').click();
  // One press is a hit, two are an accent.
  steps.forEach((line, pad) => line.forEach((value, step) => {
    for (let press = 0; press < value; press++) pressStep(pad, step);
  }));
}

// Where a step must sound, worked out here from the tempo and nothing else: frames from the start of the bar.
function frameOf(step, { tempo, swing }, rate) {
  const eighth = PPQ / 2;
  const tick = Math.floor(step / 2) * eighth + (step % 2 ? Math.floor((eighth * swing) / 100) : 0);
  return Math.ceil(((tick / PPQ) * 60 * rate) / tempo - 1e-6);
}

// Other sounds with nothing struck.
function setKit(name) {
  putOn(KITS[name]);
  show();
  return send({ tap: { sounds } });
}

async function exactFrames(name, meter, tempo, swing, rate) {
  setKit(name);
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
      sounds[pad][value] = (await render(rate, 0.7, [...first(), { tap: { pad, value } }])).samples;
    }
  }

  const bar = frameOf(steps, { tempo, swing }, rate);
  const seconds = (2 * bar) / rate;
  const { samples, lights } = await render(rate, seconds, [...first(), { play: true }]);
  const origin = lights[0]?.frame ?? 0;
  const hits = [];
  for (let n = 0; n < 2 * steps; n++) {
    const step = n % steps;
    const pad = order[(step * 3) % 7];
    const frame = origin + Math.floor(n / steps) * bar + frameOf(step, wanted, rate);
    if (frame < samples.length) hits.push({ one: sounds[pad][1 + (step % 2)], frame, step });
  }

  const title = `${name} kit, ${meter}, ${tempo} bpm, swing ${swing} %, ${rate} Hz`;
  const left = difference(samples, hits);
  check(`${title}: every step sounds on its frame`, left < 1e-5,
    `${hits.length} hits; the output minus each sound at its frame leaves ${left.toExponential(1)}`);
  const late = hits.map((hit, n) => (n === 5 ? { ...hit, frame: hit.frame + 1 } : hit));
  const seen = difference(samples, late);
  check(`${title}: one hit one frame off would show`, seen > 1e-3, `it leaves ${seen.toExponential(1)}`);
  const wrong = hits.filter(({ frame, step }, n) => lights[n]?.frame !== frame || lights[n]?.step !== step);
  check(`${title}: the light is told the same frames`, wrong.length === 0, `${hits.length - wrong.length} of ${hits.length}`);
}

async function speed() {
  const full = { meter: '4/4', tempo: 174, swing: 50, steps: PADS.map(() => row('Xx'.repeat(8))) };
  const { samples, ms } = await render(48000, 60, [{ pattern: full }, { tap: { sounds } }, { play: true }]);
  const peak = samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  check('all eight drums on every step stay under the limiter’s ceiling', peak > 0.5 && peak <= 0.7080, `peak ${peak.toFixed(4)}`);
  const share = ms / 600;
  check('it is far faster than it needs to be', share < 25, `60 s took ${ms.toFixed(0)} ms, ${share.toFixed(2)} % of one core`);
}

// The drums' sounds after a press, by the page's own buttons.
function shuffled() {
  setKit('Acoustic');
  before = [];
  const seen = [sounds];
  let wrong = 0;
  for (let press = 0; press < 48; press++) {
    const pad = press % 8;
    shuffles[pad].click();
    const lately = seen.map((s) => s[pad]).filter((n, i, all) => n !== all[i - 1]).slice(-4);
    if (lately.includes(sounds[pad]) || sounds.some((n, other) => other !== pad && n !== seen.at(-1)[other])) wrong += 1;
    seen.push(sounds);
  }
  check('Shuffle gives one drum a sound it did not have lately', wrong === 0, `48 presses, ${wrong} wrong`);
  $('shuffleAll').click();
  const changed = sounds.filter((n, pad) => n !== seen.at(-1)[pad]).length;
  check('Shuffle all changes every drum', changed === PADS.length, `${changed} of 8`);
  const link = `#${address()}`;
  check('a link holds the sounds, and one without them is the first kit',
    `${readSounds(link.slice(1))}` === `${sounds}` && `${readSounds(write(pattern))}` === `${KITS.Acoustic}`, link);
  let back = 0;
  while (seen.length && !$('undo').disabled) {
    $('undo').click();
    if (`${sounds}` === `${seen.pop()}`) back += 1;
  }
  check('Undo goes all the way back', back === 49 && !seen.length, `${back} steps`);
  document.dispatchEvent(new KeyboardEvent('keydown', { code: 'Digit3', key: '#', shiftKey: true }));
  check('Shift and 3 shuffles the third drum', sounds[2] !== 1 && sounds.filter((n) => n !== 1).length === 1, sounds.join(' '));
}

function links() {
  const back = Object.values(STYLES).every(({ beat: p }) => same(read(write(p)), p));
  check('a link gives the same pattern back', back, write(STYLES.Waltz.beat));
  const broken = ['', '1', '2-44-120-50-0.0.0.0.0.0.0.0', '1-44-120-50-0.0.0', '1-44-x-50-0.0.0.0.0.0.0.0', '1-44-120-50-zzzzzz.0.0.0.0.0.0.0'];
  check('a broken link is refused', broken.every((t) => read(t) === null), `${broken.length} kinds`);
  check('the last change is stored', store.get('pattern') === address(), store.get('pattern'));
}

async function lightOnTheGrid() {
  // The synthesized closed hat is 40 ms long, so on every step there is silence before the next one.
  const every = { meter: '4/4', tempo: 120, swing: 58, steps: EMPTY_STEPS() };
  every.steps[2].fill(2);
  setGrid(every);
  await setKit('Synth');
  await sleep(1500); // until what was struck by the checks before has rung out
  const litStep = () => [...stepAt(0, 0).parentNode.children].findIndex((step) => step.classList.contains('lit'));
  await lightAndSound(STEPS, 50, litStep, async () => {
    await sleep(3000);
    setDial('tempo', 95);
    await sleep(2500);
    setDial('swing', 66);
    await sleep(2500);
  });
}

// What a person sees: the steps of the grid, and the buttons that are lit.
const grid = () => PADS.map((_, pad) => [...stepAt(pad, 0).parentNode.children].map((step) => step.dataset.level).join('')).join(' ');
const pressed = (id) => [...$(id).children].filter((b) => b.ariaPressed === 'true').map((b) => b.textContent).join(' and ');
const press = (id, name) => [...$(id).children].find((b) => b.textContent === name).click();
const picture = () => [grid(), $('tempo').value, $('swing').value, pressed('meter'), pressed('beats'), pressed('kits'), `${sounds}`].join(' | ');

// Keeps everything it is given, and puts out silence.
const TAPE = `registerProcessor('tape', class extends AudioWorkletProcessor {
  process([[input]]) { if (input) this.port.postMessage({ frame: currentFrame, input: input.slice() }); return true; }
});`;

// How loud each step of a bar is, in the lows and in the highs, in decibels and 32 numbers. `at` has the frame of each step
// and of the one after the last. A hit one frame aside, which the rounding to frames can make, leaves them as they are.
function loudness(samples, at) {
  const levels = [];
  for (const { frame, step, next } of at) {
    let low = 0;
    let high = 0;
    for (let i = frame; i < next; i++) {
      low += samples[i] ** 2;
      high += (samples[i] - (samples[i - 1] ?? 0)) ** 2;
    }
    levels[2 * step] = 10 * Math.log10(low / (next - frame) + 1e-6);
    levels[2 * step + 1] = 10 * Math.log10(high / (next - frame) + 1e-6);
  }
  return levels;
}
const apart = (a, b) => (a.length === b.length ? a.reduce((sum, x, i) => sum + Math.abs(x - b[i]), 0) / a.length : Infinity);
// The bar that begins at the nth of the steps told of.
const barFrom = (told, n, steps) => told.slice(n, n + steps).map(({ frame, step }, i) => ({ frame, step, next: told[n + i + 1].frame }));

// Rock, Play, then every style and every kit, as a person presses them, and what is seen and heard of each. What is heard
// is taken behind the volume, the last thing before the loudspeaker.
async function stylesAndKits() {
  press('beats', 'Rock');
  const { context, node, volume } = await open();
  await context.audioWorklet.addModule(`data:text/javascript,${encodeURIComponent(TAPE)}`);
  const tape = new AudioWorkletNode(context, 'tape');
  let blocks = [];
  tape.port.onmessage = ({ data }) => blocks.push(data);
  volume.disconnect();
  volume.connect(tape).connect(context.destination);
  let told = [];
  const listen = ({ data }) => {
    if (data.from !== undefined) told = told.filter(({ frame }) => frame < data.from);
    else if (data.frame !== undefined) told.push(data);
  };
  node.port.addEventListener('message', listen);
  const lights = [];
  const drawn = light;
  light = (step, message) => { lights.push(step); drawn(step, message); };

  // One bar of what is heard now.
  const bar = async () => {
    const { steps } = METERS[pattern.meter];
    await sleep(600); // until the sounds from before have rung out
    const from = told.length;
    while (told.length < from + steps + 1) await sleep(20);
    const at = barFrom(told, from, steps);
    while ((blocks.at(-1)?.frame ?? 0) < at.at(-1).next) await sleep(20);
    const start = blocks[0].frame;
    // A node with nothing at its input is not always asked, so a silent block can be missing.
    const samples = new Float32Array(blocks.at(-1).frame - start + 128);
    for (const { frame, input } of blocks) samples.set(input, frame - start);
    blocks = blocks.slice(-1);
    return loudness(samples, at.map(({ frame, step, next }) => ({ step, frame: frame - start, next: next - start })));
  };
  // The same bar from an engine of its own, which was never told anything else.
  const wanted = async (style, kitName) => {
    const { steps } = METERS[style.beat.meter];
    const beatLong = 60 / style.beat.tempo;
    const { samples, lights: told } = await render(context.sampleRate, (steps / 4) * beatLong * 2 + 0.5,
      [{ pattern: style.beat }, { tap: { sounds: KITS[kitName] } }, { play: true }]);
    return loudness(samples.map((x) => x * level()), barFrom(told, steps, steps));
  };

  $('play').click();
  let heard = await bar();
  let seen = grid();
  const styles = [];
  const suits = { House: 'Electronic', 'Hip hop': 'Trap', Swing: 'Acoustic', Waltz: 'Acoustic', Ballad: 'Synth', Rock: 'Acoustic' };
  for (const [name, kitName] of Object.entries(suits)) {
    const before = { heard, seen, lights: lights.length, told: told.length };
    press('beats', name);
    heard = await bar();
    seen = grid();
    const { steps } = METERS[pattern.meter];
    const right = apart(heard, await wanted(STYLES[name], kitName));
    const other = apart(heard, before.heard);
    // From one step to the next, over the press as well: no step twice, none left out, and never longer than a step may be.
    const longest = Math.max(...told.slice(Math.max(0, before.told - 3)).map(({ frame }, i, all) => frame - (all[i - 1]?.frame ?? frame)));
    const lit = lights.slice(before.lights - 1);
    const jumps = lit.filter((step, i) => i && step !== (lit[i - 1] + 1) % steps && step !== 0).length;
    const restarts = lit.filter((step, i) => i && step === 0 && lit[i - 1] !== steps - 1).length;
    styles.push({
      name, right, other, jumps, restarts, longest: longest / context.sampleRate,
      good: right < 0.5 && other > 3 && seen !== before.seen && pressed('beats') === name && pressed('kits') === kitName
        && jumps === 0 && restarts <= 1 && longest / context.sampleRate < 0.26,
      lit: `${pressed('beats')} and ${pressed('kits')} lit`, changed: seen !== before.seen,
    });
  }
  const all = (list, line) => list.map((one) => `${one.good ? '' : 'WRONG '}${line(one)}`).join('; ');
  check('while it plays, each style brings its beat and its sounds', styles.every((one) => one.good),
    all(styles, (one) => `${one.name}: ${one.lit}, the grid ${one.changed ? 'changes' : 'stays'}, ${one.other.toFixed(1)} dB from the one before, ${one.right.toFixed(2)} from the same made alone, ${one.jumps} steps of the light left out, at most ${(1000 * one.longest).toFixed(0)} ms between two`));

  const kits = [];
  for (const name of ['Electronic', 'Trap', 'Synth', 'Acoustic']) {
    const before = { heard, seen };
    press('kits', name);
    heard = await bar();
    seen = grid();
    const right = apart(heard, await wanted(STYLES.Rock, name));
    const other = apart(heard, before.heard);
    kits.push({ name, right, other, changed: seen !== before.seen, lit: `${pressed('beats')} and ${pressed('kits')} lit`,
      good: right < 0.5 && other > 1 && seen === before.seen && pressed('beats') === 'Rock' && pressed('kits') === name });
  }
  check('and each kit other sounds for the same beat', kits.every((one) => one.good),
    all(kits, (one) => `${one.name}: ${one.lit}, the grid ${one.changed ? 'changes' : 'stays'}, ${one.other.toFixed(1)} dB from the one before, ${one.right.toFixed(2)} from the same made alone`));

  // A beat of one's own, under another style, and back.
  press('kits', 'Trap');
  for (const [pad, step] of [[0, 1], [4, 3], [6, 15]]) pressStep(pad, step);
  setDial('tempo', 101);
  $('tempo').dispatchEvent(new Event('change'));
  const own = picture();
  const ownHeard = await bar();
  press('beats', 'House');
  const under = picture();
  const said = $('status').textContent;
  $('undo').click();
  const back = picture();
  const backHeard = await bar();
  check('Undo after a style brings one’s own beat back, with its sounds', under !== own && back === own && apart(ownHeard, backHeard) < 0.5 && said !== '',
    `the page is ${back === own ? 'the same' : `${back} and was ${own}`}, the sound ${apart(ownHeard, backHeard).toFixed(2)} dB from before; it said: ${said}`);

  $('play').click();
  await sleep(300);
  light = drawn;
  node.port.removeEventListener('message', listen);
  volume.disconnect();
  volume.connect(context.destination);
}

// A mouse goes over the steps `from` to `to` of a row, and is lifted. `meanwhile` happens before that.
function stroke(pad, from, to, meanwhile = () => {}) {
  const box = stepAt(pad, from).parentNode;
  box.setPointerCapture = () => {}; // a made-up pointer cannot be captured
  const at = (type, step) => {
    const { left, top, width, height } = stepAt(pad, step).getBoundingClientRect();
    stepAt(pad, step).dispatchEvent(new PointerEvent(type, { pointerId: 7, pointerType: 'mouse', clientX: left + width / 2, clientY: top + height / 2, bubbles: true, cancelable: true }));
  };
  at('pointerdown', from);
  at('pointermove', to);
  meanwhile();
  at('pointerup', to);
}

// Escape in the middle of a stroke puts everything back, and leaves nothing for Undo. The keys that are the page's stay the page's.
function strokesAndKeys() {
  press('beats', 'Rock');
  before = [];
  const was = picture();
  let drawn;
  stroke(1, 2, 7, () => {
    drawn = picture();
    stepAt(1, 7).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  });
  check('Escape takes a stroke back, and Undo has nothing to do', drawn !== was && picture() === was && $('undo').disabled, `${before.length} changes to undo`);
  const key = (type, code, key) => document.activeElement.dispatchEvent(new KeyboardEvent(type, { code, key, bubbles: true, cancelable: true }));
  board.focus(2, 0);
  key('keydown', 'Digit2', '2');
  const struck = pads[1].classList.contains('struck');
  const places = ['ArrowLeft', 'ArrowLeft', 'ArrowDown', 'ArrowRight', 'ArrowRight'].map((name) => { key('keydown', name, name); return document.activeElement; });
  check('on a step a digit strikes its drum, and the arrows lead to the two buttons', struck && picture() === was
    && places.every((place, n) => place === [pads[2], shuffles[2], shuffles[3], pads[3], stepAt(3, 0)][n]), places.map((place) => place.ariaLabel).join('; '));
}

// Every change can be taken back, one after the other, and all of one move of a slider is one change.
function undone() {
  press('beats', 'Rock');
  press('kits', 'Synth');
  before = [];
  const states = [picture()];
  for (const edit of [
    () => pressStep(0, 2),
    () => stroke(1, 2, 9),
    () => { for (const tempo of [113, 120, 140]) setDial('tempo', tempo); $('tempo').dispatchEvent(new Event('change')); },
    () => { setDial('tempo', 141); $('tempo').dispatchEvent(new Event('change')); },
    () => press('beats', 'Hip hop'),
    () => press('kits', 'Acoustic'),
    () => $('meter').querySelector('[data-meter="6/8"]').click(),
    () => $('clear').click(),
    () => press('beats', 'Waltz'),
  ]) {
    edit();
    states.push(picture());
  }
  const many = states.length - 1;
  states.pop();
  let back = 0;
  while (states.length && !$('undo').disabled) {
    $('undo').click();
    if (picture() === states.pop()) back += 1;
  }
  check('Undo takes back steps, sliders, meter, Clear, styles and kits', back === many && !states.length && $('undo').disabled, `${back} of ${many} changes`);
}

// Links that people have. They were made when the page had one row of beats and Hip hop was the name of a kit.
function oldLinks() {
  const links = {
    '1-44-112-50-h71c0.7lf1.9lzn9.3.0.0.0.0': 'Rock + Acoustic',
    '1-44-112-50-h71c0.7lf1.9lzn9.3.0.0.0.0-33333333': 'Rock + Trap',
    '1-44-124-54-has60.0.8yx9s.1x74o.7lf0.0.0.590': 'House + Acoustic',
    '1-44-90-64-hemvi.7r1i.9xdru.f6r.0.0.0.2a-22222222': 'Swing + Electronic',
  };
  const wrong = Object.entries(links).filter(([link, wanted]) => {
    pattern = read(link);
    putOn(readSounds(link));
    show();
    return `${pressed('beats')} + ${pressed('kits')}` !== wanted || address() !== link;
  });
  check('links from before open the same beat with the same sounds', wrong.length === 0, `${Object.keys(links).length} links, ${wrong.length} wrong`);
}

// The page had 7/8 before. Its links and what it kept open in 4/4, with every step where it was.
async function sevenEight() {
  press('beats', 'Rock');
  location.hash = '#1-78-132-50-h3lxr.7lf0.9lzn9.0.0.70.29.f6r-00000000';
  for (let wait = 0; wait < 100 && pattern.tempo !== 132; wait++) await sleep(10);
  const rows = ['X.....x.X.....', '....X.......X.', 'x.x.x.x.x.x.x.', '', '', '..........x..x', '...........x..', '......x.......'];
  const seen = `${pressed('meter')}, ${$('tempo').value} bpm, ${pressed('kits')}, ${stepAt(0, 0).parentNode.children.length} steps`;
  check('a link with 7/8 opens in 4/4 with its steps', seen === '4/4, 132 bpm, Synth, 16 steps' && grid() === rows.map((line) => row(line).join('')).join(' '), seen);
  check('and is a link with 4/4 from then on', address().startsWith('1-44-132-50-h3lxr.7lf0.') && same(read(address()), pattern), address());
}

// 3/4 and 6/8 have the same twelve steps. The numbers over them, and the wider gaps, are where the beats start.
function meters() {
  const wanted = { '4/4': '1...2...3...4...', '3/4': '1...2...3...', '6/8': '1.....2.....' };
  const wrong = Object.keys(wanted).filter((meter) => {
    $('meter').querySelector(`[data-meter="${meter}"]`).click();
    const shown = lamps.filter((lamp) => !lamp.hidden);
    const gaps = PADS.map((_, pad) => [...stepAt(pad, 0).parentNode.children].map((step) => (step.classList.contains('beat') ? '1' : '.')).join(''));
    return shown.map((lamp) => lamp.textContent || '.').join('') !== wanted[meter] || gaps.some((line) => line !== wanted[meter].replace(/\d/g, '1'));
  });
  check('each meter shows its own beats', wrong.length === 0 && $('meter').children.length === 3, Object.entries(wanted).map((one) => one.join(' ')).join(', ') + (wrong.length ? `; wrong: ${wrong}` : ''));
}

const mine = { pattern: copy(pattern), sounds };
function restore() {
  putOn(mine.sounds);
  change(() => { pattern = mine.pattern; });
  before = [];
  show();
  send({ tap: { sounds } });
}

// Save gives four bars, as they are heard when the beat has gone round for four seconds.
async function theFile() {
  for (const [style, meter, tempo] of [['House', '4/4', 124], ['Ballad', '6/8', 87], ['Hip hop', '4/4', 97]]) {
    press('beats', style);
    setDial('tempo', tempo);
    const rate = context?.sampleRate ?? 48000;
    const [left] = await wavSamples(await wavFile(32));
    const bar = left.length / BARS;
    const due = (METERS[meter].steps / 4) * (60 / tempo) * rate;
    check(`${style}: a file is whole bars long`, Number.isInteger(bar) && Math.abs(bar - due) <= 1, `${bar} frames a bar, ${due.toFixed(1)} due`);
    const before = Math.ceil((4 * rate) / bar) * bar;
    const { samples, lights } = await render(rate, (before + left.length + 6000) / rate, [...first(), { play: true }]);
    checkLoop(style, left, samples, lights[0].frame + before);
  }
  press('beats', 'Waltz');
  const { blob, name } = await pressSave();
  check('Save gives a file with a name that says what it is', name === 'waltz-beat-132bpm-3-4-4-bars.wav' && blob.type === 'audio/wav', `${name}, ${blob.size} bytes, "${$('status').textContent}"`);
  $('clear').click();
  $('save').click();
  await sleep(500);
  check('an empty beat gives no file, and the page says why', /^Not saved: there is no beat yet\.$/.test($('status').textContent), $('status').textContent);
}

async function checks() {
  await exactFrames('Acoustic', '4/4', 120, 50, 48000);
  await exactFrames('Trap', '3/4', 133, 62, 44100);
  await exactFrames('Electronic', '6/8', 97, 71, 48000);
  await exactFrames('Synth', '4/4', 141, 55, 44100);
  await stylesAndKits();
  shuffled();
  undone();
  strokesAndKeys();
  links();
  await checkAddress(keep, address, () => setDial('tempo', pattern.tempo === 111 ? 112 : 111), ['1-44-120-50-0.0.0.0.0.0.0.0-1234567', '1-44-120-50-0.0.0.0.0.0.0.0-12345678-1', '1-44-120-50-0.0.0', '1-44-x-50-0.0.0.0.0.0.0.0', '1-44-120-50-zzzzzz.0.0.0.0.0.0.0']);
  oldLinks();
  await sevenEight();
  meters();
  await speed();
  await theFile();
  await aChangeBeforeHiding(() => setDial('tempo', 90), ({ pattern }) => pattern?.tempo === 90);
  await lightOnTheGrid();
  await stopWhileItStarts();
  await heldBackAndBack();
}
