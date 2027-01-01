// The clip launcher's own checks.

const wait = async (is, ms = 6000) => {
  for (const end = performance.now() + ms; performance.now() < end;) {
    if (is()) return true;
    await sleep(10);
  }
  return is();
};
const peak = (x) => x.reduce((most, now) => Math.max(most, Math.abs(now)), 0);
const firstOther = (a, b, count) => {
  for (let n = 0; n < count; n++) if (a[n] !== b[n]) return n;
  return -1;
};
// The first frame of a bar, in whole numbers: 240 seconds go into `tempo` bars. The first frame that is not before it.
const barAt = (bar, rate, bpm) => Math.ceil((bar * 240 * rate) / bpm);
const [DRUMS, BASS, CHORDS, MELODY, SPARKS] = [0, 1, 2, 3, 4];

// What Save makes of presses, each with its frame: the left channel.
async function saved(rate, bpm, long, presses) {
  desk.set_up(rate, bpm);
  known = undefined;
  for (const [frame, ...press] of presses) desk.note(frame, ...press);
  if (!desk.save(long, 32)) throw new Error(written());
  const parts = [];
  do parts.push(new Uint8Array(desk.memory.buffer, desk.saved(), desk.saved_bytes()).slice()); while (desk.save_piece());
  return new Float32Array(await new Blob(parts).slice(-8 * long).arrayBuffer()).filter((_, n) => n % 2 === 0);
}

// What the page saves is what the worklet plays.
async function theFile() {
  const rate = 48000;
  const long = barAt(3, rate, 120);
  const file = await saved(rate, 120, long, [[0, SCENE, 0, 1], [0, CLIP, SPARKS, 3]]);
  const played = await render(rate, long / rate, [{ tempo: 120 }, { press: [SCENE, 0, 1] }, { press: [CLIP, SPARKS, 3] }]);
  const other = firstOther(file, played.samples, long);
  check('what is saved is what is played', file.length === long && peak(file) > 0.1 && other < 0, other < 0 ? 'bit for bit' : `first difference at frame ${other}`);
  const seconds = long / rate;
  check('it is far faster than it needs to be', played.ms < 200 * seconds, `${(played.ms / (10 * seconds)).toFixed(2)} % of one core, with making the loops`);
}

// A clip that is pressed while others play begins on the frame of the next bar, and from there on it is that clip.
async function onItsBar(rate, bpm) {
  const bar = barAt(1, rate, bpm);
  const long = barAt(2, rate, bpm);
  const both = await saved(rate, bpm, long, [[0, CLIP, BASS, 1], [bar >> 1, CLIP, MELODY, 1]]);
  const bass = await saved(rate, bpm, long, [[0, CLIP, BASS, 1]]);
  const melody = await saved(rate, bpm, long, [[0, CLIP, MELODY, 1]]);
  const before = firstOther(both, bass, bar);
  const off = (start) => {
    let most = 0;
    for (let n = start; n < long; n++) most = Math.max(most, Math.abs(both[n] - bass[n] - melody[n - start]));
    return most;
  };
  check(`at ${rate} Hz and ${bpm} beats a minute a clip begins on its bar`, before < 0 && off(bar) < 1e-6 && peak(melody) > 0.05,
    `frame ${bar}, difference ${off(bar).toExponential(1)}`);
  // The deliberate break: the same comparison, one frame off.
  check('and one frame early or late would be noticed', off(bar + 1) > 1e-3 && off(bar - 1) > 1e-3, `difference ${off(bar + 1).toFixed(3)}`);
}

const cell = (track, scene) => cells[scene][track].made;
const has = (track, scene, name) => cell(track, scene).classList.contains(name);
const says = (track, scene) => cell(track, scene).ariaLabel;

async function whileItPlays() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const ear = new AnalyserNode(now, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(now, { gain: 0 })).connect(now.destination);
  const wave = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(wave); return peak(wave); };
  const shown = () => `level ${loud().toFixed(4)}`;

  const untouched = asksToStay();
  cell(DRUMS, 1).click();
  check('the first clip begins at once', await wait(() => has(DRUMS, 1, 'plays') && loud() > 0.02, 1500), `${shown()}, ${says(DRUMS, 1)}`);
  cell(BASS, 1).click();
  await wait(() => has(BASS, 1, 'waits'), 1000);
  check('one that waits says so, and how long', /^in [1-4]$/.test(cells[1][BASS].state.textContent) && !has(BASS, 1, 'plays'), `"${cells[1][BASS].state.textContent}", ${says(BASS, 1)}`);
  check('and then it plays', await wait(() => has(BASS, 1, 'plays')), says(BASS, 1));
  check('on the first beat of a bar', beat.number % BEATS === 0 && beat.number > 0, `beat ${beat.number}`);

  cell(BASS, 2).click();
  await wait(() => has(BASS, 2, 'waits'), 1000);
  const both = has(BASS, 1, 'plays') && has(BASS, 1, 'ends');
  cell(BASS, 2).click();
  const back = await wait(() => !has(BASS, 2, 'waits'), 1000);
  const from = beat.number;
  await wait(() => beat.number >= from + BEATS + 1);
  check('pressed again before its bar it is taken back', both && back && has(BASS, 1, 'plays') && !has(BASS, 2, 'plays'), `${says(BASS, 1)}; ${says(BASS, 2)}`);

  cell(BASS, 1).click();
  await wait(() => has(BASS, 1, 'ends'), 1000);
  const ending = says(BASS, 1);
  check('a clip that plays is ended by a press, on the bar', await wait(() => !has(BASS, 1, 'plays')) && has(DRUMS, 1, 'plays') && beat.number % BEATS === 0, `${ending}; beat ${beat.number}`);

  // Undo is one more press: it comes on the bar, and the other tracks go on.
  cell(BASS, 1).click();
  await wait(() => has(BASS, 1, 'plays'));
  $('undo').click();
  const ends = await wait(() => has(BASS, 1, 'ends'), 1000) && has(BASS, 1, 'plays');
  const gone = await wait(() => !has(BASS, 1, 'plays')) && beat.number % BEATS === 0 && has(DRUMS, 1, 'plays');
  check('Undo ends the clip on the bar', ends && gone, `${says(BASS, 1)}; beat ${beat.number}; "${$('status').textContent}"`);
  $('redo').click();
  check('and Redo brings it back', await wait(() => has(BASS, 1, 'plays')) && has(DRUMS, 1, 'plays'), says(BASS, 1));
  cell(BASS, 2).click();
  await wait(() => has(BASS, 2, 'waits'), 1000);
  $('undo').click();
  const left = await wait(() => !has(BASS, 2, 'waits') && !has(BASS, 1, 'ends'), 1000);
  const since = beat.number;
  await wait(() => beat.number >= since + BEATS + 1);
  check('Undo before the bar: nothing changes', left && has(BASS, 1, 'plays') && !has(BASS, 2, 'plays'), `${says(BASS, 1)}; ${says(BASS, 2)}`);

  document.dispatchEvent(new KeyboardEvent('keydown', { key: '4' }));
  await wait(() => tracks.some(({ waits }) => waits === 3), 1000);
  const wanted = tracks.map((_, track) => (desk.bars(track, 3) ? 3 : undefined));
  await wait(() => tracks.every(({ plays, waits }, n) => plays === wanted[n] && waits === undefined));
  check('a key starts a row, and a track with nothing there ends', tracks.every(({ plays }, n) => plays === wanted[n]), tracks.map(({ plays }) => plays ?? '-').join(' '));

  // As fast as hands can: every press is answered, and what is shown is what plays.
  for (let n = 0; n < 60; n++) {
    const all = [...document.querySelectorAll('.clip, .scene')];
    all[Math.floor(Math.random() * all.length)].click();
    await sleep(25);
  }
  check('sixty presses in two seconds are all answered', await wait(() => asked === 0, 2000) && playing, `${asked} open, "${$('status').textContent}"`);

  $('tempo').value = 150;
  $('tempo').dispatchEvent(new Event('input'));
  $('tempo').dispatchEvent(new Event('change'));
  check('another tempo is silent first', await wait(() => !playing && lit === -1 && loud() < 1e-4 && tempo === 150), `${shown()}, "${$('status').textContent}"`);
  await wait(() => $('undo').title === 'Tempo', 1000);
  const only = steps.past.length === 1;
  $('undo').click();
  const slower = await wait(() => tempo === 112 && $('tempo').value === '112', 1000);
  $('redo').click();
  check('in silence only the tempo can be taken back', only && slower && await wait(() => tempo === 150 && $('tempo').value === '150', 1000), `${steps.past.map(({ name }) => name)}; ${tempo}`);
  cell(DRUMS, 2).click();
  await wait(() => beat.number === 0);
  const first = beat.at;
  await wait(() => beat.number >= 4);
  check('and then the beats come as fast', beat.at - first === barAt(1, now.sampleRate, 150) * (beat.number / 4), `4 beats in ${beat.at - first} frames`);
  const bytes = await (await wavFile(24)).arrayBuffer();
  const worked = asksToStay();
  await pressSave();
  check('leaving the page asks only when something was played that no file has', !untouched && worked && !asksToStay(), `asks ${untouched} untouched, ${worked} after playing, ${asksToStay()} with the file`);
  check('Save while it plays', bytes.byteLength > 6 * now.sampleRate && playing, `${bytes.byteLength} bytes`);

  $('end').click();
  check('End is silence at the bar', await wait(() => !playing && loud() < 1e-4), shown());
  const [end] = [(await wavFile(24)).size];
  await sleep(300);
  check('and the file ends there', (await wavFile(24)).size === end, `${end} bytes`);

  // Stop and Play again before the stop is heard.
  $('play').click();
  await wait(() => lit >= 0);
  $('play').click();
  $('play').click();
  await sleep(700);
  check('Stop and Play at once: it plays', playing && lit >= 0 && loud() > 0.005, shown());
  $('play').click();
  check('Stop is silence', await wait(() => lit === -1 && loud() < 1e-4) && !playing, shown());

  // Two presses to end, the second with nothing left.
  cell(DRUMS, 1).click();
  await wait(() => has(DRUMS, 1, 'plays'));
  press(HALT);
  press(STOP_ALL);
  // The page rests when it takes the end as heard. That clock can be seconds behind, so this waits long and says how long.
  const pressed = performance.now();
  const rests = await wait(() => !playing && lit === -1 && asked === 0, 15000);
  check('a press that comes too late leaves the page at rest', rests, `playing ${playing}, ${asked} open, after ${(performance.now() - pressed).toFixed(0)} ms`);
  node.disconnect(ear);
  node.connect(volume).connect(now.destination);
}

// Hands that are faster than the bars, and a loudspeaker that is far behind them, as wireless ones are.
async function fastAndLate() {
  const { context: now, node, volume } = await open();
  volume.disconnect();
  const silent = new GainNode(now, { gain: 0 });
  node.connect(silent).connect(now.destination);
  const real = light;
  const beats = [];
  let marks; // whether one cell waits, each time that changes
  light = (step, report) => {
    real(step, report);
    if (report?.what === BEAT) beats.push(report.number);
    if (marks && marks.at(-1) !== has(BASS, 2, 'waits')) marks.push(!marks.at(-1));
  };
  const late = 0.2;
  now.getOutputTimestamp = () => ({ contextTime: now.currentTime - late, performanceTime: performance.now() });
  readings = [];

  cell(DRUMS, 1).click();
  await wait(() => beats.length > 0);
  const since = performance.now();
  const bars = (2 * 240000) / tempo;
  let presses = 0;
  while (performance.now() - since < bars) {
    cell(MELODY, presses++ % 2 ? 1 : 3).click();
    await sleep(15);
  }
  await wait(() => asked === 0, 2000);
  const holes = beats.filter((number, n) => number !== beats[0] + n).length;
  check('presses every 15 ms leave no hole in the beats', holes === 0 && beats.length >= 8, `${presses} presses, ${beats.length} beats, ${holes} holes`);

  cell(BASS, 1).click();
  await wait(() => has(BASS, 1, 'plays'));
  marks = [false];
  cell(BASS, 2).click();
  await wait(() => has(BASS, 2, 'plays'));
  await sleep(300);
  check(`a clip that waits is marked once, ${1000 * late} ms late`, marks.join() === 'false,true,false', marks.join(' '));
  light = real;
  $('play').click();
  await wait(() => lit === -1);
}

async function checks() {
  await theFile();
  for (const [rate, bpm] of [[44100, 97], [48000, 112], [48000, 173]]) await onItsBar(rate, bpm);
  const unnamed = [...document.querySelectorAll('.machine button, .machine input')].filter((one) => !(one.ariaLabel || one.textContent || one.labels?.length));
  check('every control has a name', unnamed.length === 0, `${unnamed.length} without`);
  await whileItPlays();
  await fastAndLate();
  await stopWhileItStarts(() => cell(DRUMS, 1).click(), () => $('play').click());
  check('and no press is left without an answer', asked === 0, `${asked} open`);
}

function restore() {
  $('tempo').value = 112;
  $('tempo').dispatchEvent(new Event('input'));
  retune();
}
