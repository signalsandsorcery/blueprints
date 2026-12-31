// The synth's own checks.

const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
// How bright a sound is: the size of its steps from sample to sample against the size of its samples.
const brightness = (samples) => {
  let [steps, size] = [0, 0];
  for (let i = 1; i < samples.length; i++) { steps += (samples[i] - samples[i - 1]) ** 2; size += samples[i] ** 2; }
  return Math.sqrt(steps / size);
};
const setKnob = (id, value) => setDial(id, kit.position_of(numberOf[id], value));
const note = { tap: { id: 57, key: 57, velocity: 0.8 } };

function controls() {
  const made = table.filter(({ id }) => $(id)?.matches('input[type=range], .choice')).length;
  check('every control of the engine is on the page', table.length === 17 && made === table.length, `${made} of ${table.length}`);
  setKnob('cutoff', 1000);
  // The knob has a thousand places, so it stands on the one nearest to 1000 Hz.
  const text = $('cutoff').parentElement.querySelector('output').textContent.replace(/\s+/g, ' ').trim();
  const value = values[numberOf.cutoff];
  check('a knob shows the value the engine gives it', Math.abs(value - 1000) < 8 && text === `${Math.round(value)} Hz`, `${value.toFixed(1)} as "${text}"`);
}

function drawings() {
  $('shape').children[0].click();
  const sine = shown.wave;
  $('shape').children[3].click();
  const pulse = shown.wave;
  // Two cycles are drawn. A sine is at its top a quarter of the way through the first, and a pulse is high or low
  // everywhere but on its rounded jumps.
  const top = sine[sine.length / 8];
  const flat = pulse.filter((x) => Math.abs(Math.abs(x) - 1) < 0.05).length / pulse.length;
  check('the wave drawn is the oscillator’s', Math.abs(top - 1) < 0.01 && flat > 0.9 && flat < 1, `the sine is ${top.toFixed(3)} at a quarter of a cycle, ${(100 * flat).toFixed(0)} % of the pulse is at ±1`);
  setKnob('cutoff', 1000);
  setKnob('resonance', 0.707);
  setKnob('sweep', 0);
  // 1 kHz is where the second upright line is, and a low pass is 3 dB down at its cutoff.
  const at = Math.round(marks[1] * (shown.curve.length - 1));
  check('the curve drawn is the filter’s', Math.abs(shown.curve[at] + 3) < 0.3 && shown.curve[0] > -0.1 && shown.curve.at(-1) < -40, `${shown.curve[at].toFixed(2)} dB at 1 kHz, ${shown.curve[0].toFixed(2)} dB at 20 Hz, ${shown.curve.at(-1).toFixed(1)} dB at 20 kHz`);
}

async function aKey() {
  $('shape').children[2].click();
  setKnob('cutoff', 200);
  const dark = await render(48000, 1, [...first(), note]);
  setKnob('cutoff', 8000);
  const bright = await render(48000, 1, [...first(), note]);
  const peak = loudest(bright.samples);
  check('a key sounds, under the limiter’s ceiling', peak > 0.05 && peak <= 0.708, `peak ${peak.toFixed(3)}`);
  const [low, high] = [brightness(dark.samples), brightness(bright.samples)];
  check('the cutoff knob is heard', high > 3 * low, `brightness ${low.toFixed(3)} at 200 Hz and ${high.toFixed(3)} at 8 kHz`);
  const again = await render(48000, 1, [...first(), note]);
  const same = bright.samples.every((x, i) => x === again.samples[i]);
  check('the same keys give the same samples', same, `${bright.samples.length} frames`);
  // A press and its release in the same block, as from a page that was busy for a moment.
  const tapped = await render(48000, 1, [...first(), note, { tap: { id: note.tap.id } }]);
  const [early, late] = [loudest(tapped.samples.slice(0, 9600)), loudest(tapped.samples.slice(-9600))];
  check('a key let go at once still sounds, and then is silent', early > 0.05 && late === 0, `peak ${early.toFixed(3)}, and ${late} in the last fifth of a second`);
  const quiet = await render(48000, 1, first());
  check('and no key is silence', loudest(quiet.samples) === 0, `peak ${loudest(quiet.samples)}`);
}

// A knob is dim exactly when it changes nothing: turned from one end to the other, it leaves every sample as it was.
async function dimKnobs() {
  const second = { tap: { id: 64, key: 64, velocity: 0.8 } };
  const wakes = {
    width: () => $('shape').children[3].click(),
    glide: () => $('voices').children[1].click(),
    lfo: () => setKnob('vibrato', 1),
  };
  const ends = async (id) => {
    const sounds = [];
    for (const end of [0.02, 0.98]) {
      setDial(id, end);
      sounds.push((await render(48000, 1, [...first(), note, second])).samples);
    }
    return { dim: $(id).parentElement.classList.contains('idle'), same: sounds[0].every((x, i) => x === sounds[1][i]) };
  };
  const found = [];
  for (const [id, wake] of Object.entries(wakes)) {
    restore();
    const asleep = await ends(id);
    wake();
    found.push({ id, asleep, awake: await ends(id) });
  }
  check('a knob is dim when it changes nothing, and only then', found.every(({ asleep, awake }) => asleep.dim && asleep.same && !awake.dim && !awake.same),
    found.map(({ id, asleep, awake }) => `${id}: ${asleep.dim ? 'dim' : 'bright'} and ${asleep.same ? 'the same' : 'heard'}, then ${awake.dim ? 'dim' : 'bright'} and ${awake.same ? 'the same' : 'heard'}`).join('; '));
}

// A knob dragged while the browser holds the sound back: its messages wait, and the engine has room for 1024.
async function manyMoves() {
  const move = (n) => ({ values: values.map((value, control) => (control === numberOf.cutoff ? 200 + 78 * n : value)) });
  const moves = Array.from({ length: 100 }, (_, n) => move(n + 1));
  const piled = await render(48000, 1, [...moves, note]);
  const last = await render(48000, 1, [move(100), note]);
  const same = piled.samples.every((x, i) => x === last.samples[i]);
  check('after a hundred moves of a knob before one block, the last one sounds', same && loudest(piled.samples) > 0.05, `${moves.length * values.length} values sent, the sound is ${same ? 'the same as' : 'not the same as'} with the last move alone`);
}

async function tune() {
  const { samples, lights } = await render(48000, 20, [...first(), { play: true }]);
  const peak = loudest(samples);
  check('the tune stays under the limiter’s ceiling by itself', peak > 0.1 && peak < 0.6, `peak ${peak.toFixed(3)}`);
  // 104 beats a minute: a step is half a beat.
  const step = (48000 * 60) / 104 / 2;
  const even = lights.every(({ frame, step: n }, at) => n === at % 32 && Math.abs(frame - lights[0].frame - at * step) <= 1);
  check('its steps are told on their frames', lights.length >= 68 && even, `${lights.length} steps in 20 s`);
}

// The most the page can ask for: twelve keys held under the tune, so that all sixteen voices sound and notes are taken
// away all the time.
async function speed() {
  const held = Array.from({ length: 12 }, (_, n) => ({ tap: { id: n, key: 36 + 3 * n, velocity: 0.3 } }));
  const { samples, ms } = await render(48000, 20, [...first(), ...held, { play: true }]);
  const peak = loudest(samples);
  check('sixteen voices are far faster than they need to be', peak > 0.1 && peak <= 0.708 && ms / 200 < 25, `20 s took ${ms.toFixed(0)} ms, ${(ms / 200).toFixed(2)} % of one core; peak ${peak.toFixed(3)}`);
}

async function keys() {
  // The letter A is the C that the keyboard has in its middle.
  const type = (kind) => document.dispatchEvent(new KeyboardEvent(kind, { code: 'KeyA', key: 'a', bubbles: true }));
  const held = () => $('keyboard').querySelectorAll('b.down').length;
  type('keydown');
  await sleep(300);
  const down = held();
  type('keyup');
  await sleep(100);
  check('a key that is held is shown, and not when it is let go', down === 1 && held() === 0, `${down} down, then ${held()}`);
  check('the engine refused nothing', $('status').textContent === '', $('status').textContent || 'no message');
}

// Save gives the tune, once through and until its last note has died away, with the sound that the knobs make.
async function theFile() {
  setKnob('cutoff', 1500);
  setKnob('release', 1.2);
  $('shape').children[3].click();
  check('its name says what it is', (await pressSave()).name === 'my-synth-tune.wav', $('status').textContent);
  const rate = context?.sampleRate ?? 48000;
  const [left] = await wavSamples(await wavFile(32));
  const round = Math.round((16 * 60 * rate) / 104);
  const { samples, lights } = await render(rate, round / rate + 0.5, [...first(), { play: true }]);
  const from = lights[0].frame;
  // The page's tune begins again after four bars, and the file's does not.
  let off = 0;
  let late = 0;
  for (let n = 0; n < round; n++) {
    off = Math.max(off, Math.abs(left[n] - samples[from + n]));
    late = Math.max(late, Math.abs(left[n] - samples[from + n + 1]));
  }
  check('the file is the tune as it is heard, sample for sample', off === 0 && loudest(left) > 0.05, `${off} off in ${round} frames, the loudest is ${loudest(left).toFixed(3)}`);
  check('and one frame late would be noticed', late > 1e-4, `${late.toFixed(4)} off`);
  const tail = left.subarray(round);
  check('it ends when the last note has died away', tail.length > rate && loudest(tail.subarray(0, rate / 10)) > 0 && loudest(tail.subarray(-rate / 100)) === 0, `${(tail.length / rate).toFixed(2)} s after the four bars, the last 10 ms are ${loudest(tail.subarray(-rate / 100))}`);
  say('');
}

// The sound is in the address.
async function theAddress() {
  const with_ = (id, value) => numbersToText(values.with(numberOf[id], value));
  await checkAddress(keep, written, () => { setKnob('cutoff', 1500); $('shape').children[3].click(); },
    [numbersToText(values.slice(1)), numbersToText([...values, 0]), with_('cutoff', 1e6), with_('cutoff', -1), with_('shape', 9), with_('shape', 0.5), with_('release', 'x')]);
  // Every place of every knob comes back as the engine has it.
  const off = table.flatMap(({ choices }, number) => (choices.length ? [] : Array.from({ length: 101 }, (_, n) => kit.value_at(number, n / 100)))).filter((value) => Math.fround(short(value)) !== value);
  check('a knob is where it was, to the bit', !off.length, `${off.length} are not`);
  say('');
}

// The controls go to where they are when the page comes with no sound of anybody's.
const starts = table.map(({ start }) => start);
function asNew() {
  putBack(starts);
}
function putBack(all) {
  setAll(all);
}
const mine = [...values]; // what the page was opened with
function restore() {
  putBack(mine);
}

// A knob is moved in three places and let go: one step.
function letGo_(id, value) {
  for (const part of [0.3, 0.6, 1]) setKnob(id, value * part);
  $(id).dispatchEvent(new Event('change', { bubbles: true }));
}

async function checks() {
  asNew();
  controls();
  drawings();
  await aKey();
  await manyMoves();
  await dimKnobs();
  asNew();
  await tune();
  await theFile();
  asNew();
  await theAddress();
  asNew();
  await checkSteps(steps, [['Cutoff', () => letGo_('cutoff', 1500)], ['Shape, Pulse', () => $('shape').children[3].click()], ['Release', () => letGo_('release', 1.2)]], () => `${values}|${[...document.querySelectorAll('output')].map((o) => o.textContent)}`);
  asNew();
  await keys();
  await speed();
  await stopWhileItStarts();
}
