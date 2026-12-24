// The drum machine's own checks.

const PPQ = 26880; // ticks in a quarter note, as `procession` counts them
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
  const back = Object.values(BEATS).every((p) => same(read(write(p)), p));
  check('a link gives the same pattern back', back, write(BEATS.Seven));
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
  const litStep = () => cells[0].findIndex(({ box }) => box.classList.contains('lit'));
  await lightAndSound(STEPS, 50, litStep, async () => {
    await sleep(3000);
    setDial('tempo', 95);
    await sleep(2500);
    setDial('swing', 66);
    await sleep(2500);
  });
}

const mine = { pattern: copy(pattern), sounds };
function restore() {
  putOn(mine.sounds);
  before = [];
  change(() => { pattern = mine.pattern; });
  send({ tap: { sounds } });
}

async function checks() {
  await exactFrames('Acoustic', '4/4', 120, 50, 48000);
  await exactFrames('Hip hop', '7/8', 133, 62, 44100);
  await exactFrames('Electronic', '4/4', 97, 71, 48000);
  await exactFrames('Synth', '4/4', 141, 55, 44100);
  shuffled();
  links();
  await speed();
  await aChangeBeforeHiding(() => setDial('tempo', 90), ({ pattern }) => pattern?.tempo === 90);
  await lightOnTheGrid();
  await stopWhileItStarts();
}
