// The mixer's own checks: what the engine makes of the page's messages, without a loudspeaker, and then hands on the real page.

const peak = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const apart = (a, b) => a.reduce((most, x, n) => Math.max(most, Math.abs(x - b[n])), 0);
const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(20)) if (what()) return true;
  return Boolean(what());
};
const [KICK, , , BASS, , , , LEAD] = names.keys();

// Nothing is mixed yet, but for `change`.
function flat(change = () => {}) {
  const made = written(false);
  change(made.strips);
  return made;
}
const only = (track, more = () => {}) => flat((strips) => { strips[track][SOLO] = true; more(strips[track]); });

async function theEngine(rate) {
  const tracks = names.map((_, track) => ({ sound: makeTrack(track, rate) }));
  const played = async (mix) => (await render(rate, 3, [mix, ...tracks, { play: true }])).samples;

  const bass = await played(only(BASS));
  const loud = peak(bass);
  check(`${rate} Hz: a solo is heard`, loud > 0.01, `peak ${loud.toFixed(3)}`);
  const muted = await played(flat((strips) => strips.forEach((strip, track) => { strip[MUTE] = track !== BASS; })));
  check(`${rate} Hz: a solo is the same as all others muted`, apart(bass, muted) < 1e-6, `apart ${apart(bass, muted).toExponential(1)}`);
  const lower = await played(only(BASS, (strip) => { strip[LEVEL] = -20; }));
  const tenth = apart(lower.map((x) => x * 10), bass) / loud;
  check(`${rate} Hz: a fader at −20 dB makes it a tenth`, tenth < 1e-3, `${(100 * tenth).toFixed(3)} % off`);
  const right = peak(await played(only(BASS, (strip) => { strip[PAN] = 1; })));
  check(`${rate} Hz: a pan to the right leaves the left silent`, right < 1e-4 * loud, `peak ${right.toExponential(1)}`);
  const thin = await played(only(BASS, (strip) => { strip[INSERT] = effects.indexOf('Thin'); }));
  check(`${rate} Hz: an effect is heard`, apart(thin, bass) > 0.1 * loud && peak(thin) > 0, `apart ${apart(thin, bass).toFixed(3)}`);
  const none = peak(await played(flat((strips) => { for (const strip of strips) strip[MUTE] = true; })));
  check(`${rate} Hz: with all muted it is silent`, none === 0, `peak ${none}`);
}

// Save gives the second round of the four bars, as the audio thread plays it.
async function theFile() {
  $('ours').click();
  hit(LEAD, '.mute');
  const rate = context?.sampleRate ?? 48000;
  const made = wavFile(32);
  const mixed = copy(mix);
  $('flat').click(); // the file is being made already, and keeps its mix
  const [left] = await wavSamples(await made);
  const tracks = names.map((_, track) => ({ sound: makeTrack(track, rate) }));
  const long = tracks[0].sound.length;
  check('the file is the four bars', left.length === long, `${left.length} frames`);
  const { samples } = await render(rate, (2 * long + 6000) / rate, [mixed, ...tracks, { play: true }]);
  // The music comes out of the mixer a little late. How much, the sound itself says: it is where both are the same.
  let late = 0;
  while (late < 5000 && left.subarray(0, 2000).some((x, n) => x !== samples[long + late + n])) late++;
  checkLoop('the mix', left, samples, long + late);
  const { name } = await pressSave();
  check('its name says what it is', name === 'mixer-4-bars.wav', name);
  say('');
}

async function speed() {
  const tracks = names.map((_, track) => ({ sound: makeTrack(track, 48000) }));
  const { ms } = await render(48000, 60, [written(true), ...tracks, { play: true }]);
  check('it is far faster than it needs to be', ms < 15000, `60 s took ${ms.toFixed(0)} ms, ${(ms / 600).toFixed(2)} % of one core`);
}

// The strip of a track on the page, and what a hand does there.
const strip = (track) => strips[track].made;
const hit = (track, what) => strip(track).querySelector(what).click();
function pull(track, box, ...places) {
  const input = strip(track).querySelector(`${box} input`);
  for (const at of places) {
    input.value = at; // from 0 to 1: a knob with a taper goes by places
    input.dispatchEvent(new Event('input'));
  }
  return () => input.dispatchEvent(new Event('change'));
}
const letters = (track, key, more) => {
  const input = strip(track).querySelector('.level input');
  input.focus();
  input.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key, ...more }));
};

function hands() {
  $('flat').click();
  const begun = copy(mix);
  pull(KICK, '.level', 0.7, 0.6, 0.5)();
  const down = mix.strips[KICK][LEVEL];
  check('a drag of a fader is one step', down < -10 && down > -14 && past.length && same(past.at(-1), begun), `${down} dB`);
  undo();
  check('Undo takes it back, on the page too', same(mix, begun) && strip(KICK).querySelector('.level output').textContent === '0.0 dB', strip(KICK).querySelector('.level output').textContent);

  // Undo while the hand still holds the knob, and then the hand goes on.
  hit(LEAD, '.mute');
  pull(KICK, '.level', 0.7);
  undo();
  const between = mix.strips[KICK][LEVEL] === 0 && mix.strips[LEAD][MUTE];
  pull(KICK, '.level', 0.6)();
  undo();
  check('Undo in the middle of a drag takes back the drag and nothing else', between && mix.strips[KICK][LEVEL] === 0 && mix.strips[LEAD][MUTE], `kick ${mix.strips[KICK][LEVEL]} dB, lead muted ${mix.strips[LEAD][MUTE]}`);
  undo();
  check('and the step before it is still there', same(mix, begun), `${past.length} steps left`);

  letters(BASS, 's');
  const alone = strips.filter(({ made }) => made.classList.contains('silent')).length;
  letters(BASS, 'm');
  check('the keys S and M work on the strip with the focus', mix.strips[BASS][SOLO] && mix.strips[BASS][MUTE] && alone === TRACKS - 1, `${alone} strips dimmed by the solo`);
  letters(BASS, 'z', { ctrlKey: true });
  letters(BASS, 'z', { ctrlKey: true });
  check('and Ctrl Z', same(mix, begun), `${past.length} steps left`);
  check('the browser keeps the mix', same(kept(), mix), localStorage.getItem(KEY)?.slice(0, 40) ?? 'nothing kept');
  const unnamed = [...document.querySelectorAll('.desk input, .desk select, .desk button')].filter((one) => !names.concat('Master').some((name) => one.ariaLabel?.startsWith(name)));
  check('every control of the desk says to which track it belongs', unnamed.length === 0, `${unnamed.length} without`);
}

async function whileItPlays() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const wave = new Float32Array(ear.fftSize);
  const level = () => { ear.getFloatTimeDomainData(wave); return peak(wave); };
  const heard = () => wait(() => level() > 0.02);
  const silent = () => wait(() => level() < 1e-4);
  const shown = () => level().toFixed(4);

  $('flat').click();
  $('play').click();
  check('Play is heard', await heard(), `level ${shown()}`);
  hit(BASS, '.solo');
  await sleep(300);
  check('a solo is heard', await heard(), `level ${shown()}`);
  hit(BASS, '.mute');
  check('Mute wins over it: silence', await silent(), `level ${shown()}`);
  hit(BASS, '.mute');
  check('and the track comes back', await heard(), `level ${shown()}`);
  const drop = pull(BASS, '.level', 0.5, 0.2, 0);
  check('a fader pulled down is silence, also before the hand lets go', await silent(), `level ${shown()}`);
  drop();
  undo();
  check('and Undo is heard', await heard(), `level ${shown()}`);

  const insert = strip(BASS).querySelector('.insert');
  let least = Infinity;
  for (let n = 0; n < 20; n++) {
    insert.value = n % effects.length;
    insert.dispatchEvent(new Event('change'));
    await sleep(100);
    least = Math.min(least, level());
  }
  check('twenty effects in two seconds, and it plays on', least > 0.005 && !$('status').textContent, `at least ${least.toFixed(3)}, "${$('status').textContent}"`);

  // As many messages as a finger sends, for a second.
  let readings = 0;
  const { meter } = strips[BASS];
  const show = meter.show;
  let most = 0;
  meter.show = (channels) => { readings += 1; most = Math.max(most, channels[0].peak); show(channels); };
  for (const end = performance.now() + 1000; performance.now() < end;) {
    pull(BASS, '.level', 0.7 + 0.1 * Math.random());
    await sleep(8);
  }
  meter.show = show;
  done();
  check('the meters move while a fader does', readings >= 20 && most > 0.01, `${readings} readings in a second, peak ${most.toFixed(3)}`);

  const at = () => Number($('place').style.getPropertyValue('--at'));
  $('play').click();
  check('Stop is silence', await silent(), `level ${shown()}`);
  await wait(() => lit === -1);
  const stood = at();
  $('play').click();
  await heard();
  await sleep(200);
  check('and Play goes on from there', at() > stood && at() < stood + 0.2, `stood at ${stood.toFixed(3)}, now ${at().toFixed(3)}`);
  $('play').click();
  await wait(() => lit === -1);
  node.disconnect(ear);
  node.connect(volume).connect(now.destination);
}

const before = copy(mix);
async function checks() {
  for (const rate of [44100, 48000]) await theEngine(rate);
  await theFile();
  await speed();
  hands();
  await whileItPlays();
  await stopWhileItStarts();
}

function restore() {
  mix = copy(before);
  step = copy(before);
  past.length = future.length = 0;
  show();
  settled();
}
