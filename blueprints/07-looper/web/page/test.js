// The looper's own checks.

const wait = async (is, ms = 12000) => {
  for (const end = performance.now() + ms; performance.now() < end;) {
    if (is()) return true;
    await sleep(10);
  }
  return is();
};
const peak = (x) => x.reduce((most, now) => Math.max(most, Math.abs(now)), 0);
// The first frame of a bar after the first one, in whole numbers. The loop begins 10 ms after Play.
const barAt = (bar, rate, bpm) => Math.floor(rate / 100) + Math.ceil(((bar + 4) * 240 * rate) / bpm) - Math.ceil((4 * 240 * rate) / bpm);

// A note is held all the time, and one bar of it is recorded. What the recording adds is that bar again, in every round.
async function aRound(rate, bpm) {
  const note = [{ tempo: bpm }, { beat: false }, { tap: { down: [1, 1, 0, 0.8] } }];
  const bar = (n) => barAt(n, rate, bpm);
  const seconds = bar(5) / rate;
  const { samples: alone } = await render(rate, seconds, [...note, { play: true }]);
  const { samples: both, ms } = await render(rate, seconds, [...note, { press: [RECORD, 1] }]);
  const ten = Math.floor(rate / 100);
  const off = (from, to, late = 0) => {
    let most = 0;
    for (let i = 0; i < to - from - ten; i++) most = Math.max(most, Math.abs(both[from + i] - alone[from + i] - alone[bar(1) + i + late]));
    return most;
  };
  const rounds = [2, 3, 4].map((n) => off(bar(n), Math.min(bar(n + 1), both.length)));
  const before = both.slice(0, bar(2) - ten).reduce((most, x, i) => Math.max(most, Math.abs(x - alone[i])), 0);
  check(`at ${rate} Hz and ${bpm} beats a minute the bar comes round, on its bar`, before === 0 && Math.max(...rounds) < 1e-6 && peak(alone) > 0.05, `difference ${Math.max(...rounds).toExponential(1)} in three rounds`);
  // The deliberate break: the same comparison, one frame off.
  check('and one frame late would be noticed', off(bar(2), bar(3), 1) > 1e-3, `difference ${off(bar(2), bar(3), 1).toFixed(3)}`);
  check('it is far faster than it needs to be', ms < 200 * seconds, `${(ms / (10 * seconds)).toFixed(2)} % of one core`);
}

const states = () => layers.map(({ state }) => state).join(' ');
const finger = (element, kind, id = 1) => element.dispatchEvent(new PointerEvent(kind, { bubbles: true, pointerId: id, isPrimary: true }));

async function whileItPlays() {
  const untouched = asksToStay();
  setDial('tempo', 200);
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const wave = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(wave); return peak(wave); };
  // The loudest of a while: a phrase has holes in it.
  const loudest = async (ms) => { let most = 0; for (const end = performance.now() + ms; performance.now() < end;) { most = Math.max(most, loud()); await sleep(20); } return most; };

  finger(pads[3], 'pointerdown');
  const rings = await wait(() => loud() > 0.02, 2000);
  const pressed = pads[3].classList.contains('hit');
  finger(pads[3], 'pointerup');
  check('a pad sounds before anything runs', rings && pressed && await wait(() => !pads[3].classList.contains('hit'), 500), `level ${loud().toFixed(3)}`);
  await wait(() => loud() < 1e-4);
  finger(pads[3], 'pointerdown');
  finger(pads[3], 'pointerup');
  const quick = await loudest(400);
  check('a finger that is down for no time at all is heard', quick > 0.02, `level ${quick.toFixed(3)}`);
  await wait(() => loud() < 1e-4);
  $('beat').click();
  check('without the beat', !beatOn && $('beat').ariaPressed === 'false', 'off');

  $('lengths').children[0].click();
  $('record').click();
  check('Record waits for the bar and counts in', await wait(() => waits && /^in [1-4]$/.test(layers[0].says.textContent)), `"${layers[0].says.textContent}", "${$('recordText').textContent}"`);
  check('then it records', await wait(() => recording() === layers[0]) && !waits, states());
  finger(pads[0], 'pointerdown');
  await sleep(300);
  finger(pads[0], 'pointerup');
  check('and comes round by itself', await wait(() => layers[0].state === 'plays') && layers[0].bars === 1, `${states()}, ${layers[0].title.textContent}`);
  check('with its picture', layers[0].wave?.length === 96 && peak(layers[0].wave) > 0.02, `${layers[0].wave?.filter((x) => x > 0.002).length} columns`);
  const one = await loudest(1500);
  check('it is heard with no hand on the pads', one > 0.02, `level ${one.toFixed(3)}`);
  check('its tempo is held', $('tempo').disabled, $('tempo').title);

  // Save, while it plays. With no beat and one layer the file is what is on that layer's tape.
  const [left, right] = await wavSamples(await wavFile(32));
  const long = (240 * now.sampleRate) / tempoNow();
  check('the file is a round of the layer', Math.abs(left.length - long) <= 1 && right.length === left.length && playing, `${left.length} frames, ${long.toFixed(1)} due`);
  const { sides: [tape] } = await piece(0, 0);
  const before = Math.floor(now.sampleRate / 100); // the 10 ms from before the bar
  const apart = (late) => { let most = 0; for (let n = 0; n < 12000; n++) most = Math.max(most, Math.abs(left[n] - tape[before + n + late])); return most; };
  check('and has what was played, from its first frame on', apart(0) < 1e-6 && peak(left) > 0.05, `${apart(0).toExponential(1)} off, the loudest is ${peak(left).toFixed(3)}`);
  check('one frame late would be noticed', apart(1) > 1e-4, `${apart(1).toFixed(4)} off`);
  const [last, most] = [left.at(-1), left.reduce((so, x, n) => (n ? Math.max(so, Math.abs(x - left[n - 1])) : 0), 0)];
  check('it goes round with no click', Math.abs(left[0] - last) <= most, `a step of ${Math.abs(left[0] - last).toFixed(4)} at the join and up to ${most.toFixed(4)} inside`);
  const worked = asksToStay();
  const { name } = await pressSave();
  check('leaving the page asks only when there is a layer that no file has', !untouched && worked && !asksToStay() && name === 'loop-1-bar-200bpm.wav', `asks ${untouched} untouched, ${worked} with a layer, ${asksToStay()} with ${name}`);

  layers[0].button.click();
  await sleep(500);
  const muted = await loudest(1500);
  $('save').click();
  await sleep(200);
  const refused = $('status').textContent;
  check('with every layer silent there is no file, and the page says why', refused === 'Not saved: no layer is heard.', refused);
  layers[0].button.click();
  await sleep(500);
  const back = await loudest(1500);
  check('Mute is silence, and then it is back', muted < 1e-4 && back > one / 2, `${muted.toFixed(4)}, ${back.toFixed(3)}`);
  layers[0].input.value = 0;
  layers[0].input.dispatchEvent(new Event('input'));
  await sleep(500);
  const none = await loudest(1500);
  layers[0].input.value = FULL;
  layers[0].input.dispatchEvent(new Event('input'));
  check('its level goes down to nothing', none < 1e-4, none.toFixed(4));

  // The second layer, by the keyboard, two bars long.
  $('lengths').children[1].click();
  const key = (kind, key) => document.dispatchEvent(new KeyboardEvent(kind, { key }));
  key('keydown', 'r');
  await wait(() => recording() === layers[1]);
  key('keydown', '5');
  await sleep(400);
  key('keyup', '5');
  check('a second one, played with a key, over the first', await wait(() => layers[1].state === 'plays') && peak(layers[1].wave) > 0.02 && layers[1].bars === 2, states());
  const two = await wavSamples(await wavFile(32));
  check('a file of two layers is as long as the longer one', asksToStay() && Math.abs(two[0].length - 2 * long) <= 1, `${two[0].length} frames`);
  layers[0].button.click();
  await pressSave();
  const some = asksToStay();
  layers[0].button.click();
  await pressSave();
  check('a file without a muted layer does not count, and one with all of them does', some && !asksToStay() && !/without/.test($('status').textContent), `asks ${some} and ${asksToStay()}, "${$('status').textContent}"`);
  $('undo').click();
  check('Undo takes it off', await wait(() => layers[1].state === 'off', 2000) && layers[0].state === 'plays', states());
  $('redo').click();
  check('Redo brings it back', await wait(() => layers[1].state === 'plays', 2000), states());

  $('record').click();
  await wait(() => recording());
  $('undo').click();
  check('Undo while it records throws it away', await wait(() => layers[2].state === 'empty' && !recording(), 2000) && there() === 2, states());
  $('record').click();
  await wait(() => waits);
  $('record').click();
  check('Record again, before the bar, takes it back', await wait(() => !waits, 2000) && there() === 2, states());

  // As fast as hands can.
  for (let n = 0; n < 60; n++) {
    const all = [...document.querySelectorAll('#undo, #redo, #record, #lengths button, .pads button')].filter((one) => !one.disabled);
    all[Math.floor(Math.random() * all.length)].click();
    await sleep(25);
  }
  await wait(() => !waits && !recording(), 15000);
  check('sixty presses in two seconds leave it playing', playing && step >= 0, states());

  $('play').click();
  check('Stop is silence', await wait(() => lit === -1 || (step === -1 && loud() < 1e-4)) && !playing, `level ${loud().toFixed(5)}, step ${step}, light ${lit}, ${playing ? 'plays' : 'stopped'}`);
  const kept = states();
  $('play').click();
  await wait(() => step > 0);
  check('Play again, and the layers are there', states() === kept && playing, kept);
  $('play').click();
  $('play').click();
  await sleep(900);
  check('Stop and Play at once: it plays', playing && step >= 0, `step ${step}`);
  $('clear').click();
  check('Clear takes everything', await wait(() => states() === 'empty empty empty empty', 2000) && !$('tempo').disabled && $('save').disabled && !asksToStay(), states());
  $('play').click();
  await wait(() => step === -1 && loud() < 1e-4);
  $('beat').click();
  node.disconnect(ear);
  node.connect(volume).connect(now.destination);
}

async function checks() {
  for (const [rate, bpm] of [[44100, 97], [48000, 97], [48000, 173]]) await aRound(rate, bpm);
  const unnamed = [...document.querySelectorAll('.machine button, .machine input')].filter((one) => !(one.ariaLabel || one.textContent || one.labels?.length));
  check('every control has a name', unnamed.length === 0, `${unnamed.length} without`);
  await whileItPlays();
  await stopWhileItStarts(() => $('record').click(), () => $('play').click());
}

function restore() {
  setDial('tempo', 97);
}
