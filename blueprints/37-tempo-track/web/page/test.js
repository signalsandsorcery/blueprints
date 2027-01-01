// The checks of the tempo track: first the engine alone, called as the worklet calls it, then hands on the real page.
//
// What the engine did is read from the samples it made. Where a note should be is worked out here again, with plain arithmetic
// and none of the engine's code.

const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
};
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const point = (at, value, shape = 0) => ({ id: nextId++, at, value, shape });
const BAR = BEATS * PPQ;
const barShown = () => $('bar').querySelector('[data-part=place]').textContent;
// A line with a ramp over the whole range in two bars, a jump down, a steady bar, another ramp, and the jump back at the end.
const LINE = () => [point(0, 76, 1), point(2 * BAR, 139), point(3 * BAR, 88), point(4 * BAR, 88, 1), point(6 * BAR, 132)];

// The frame on which a tick sounds, counted from the song's beginning. Each stretch of the line begins on a whole frame: the first
// one at or after its time. Inside a ramp the tempo moves evenly over time, so the beats gone by are the area under a straight line.
function frameOf(points, tick, rate) {
  let frame = 0;
  for (let n = 0; n < points.length; n += 1) {
    const { at, value, shape } = points[n];
    const next = points[n + 1];
    const end = next && tick >= next.at ? next.at : tick;
    const beats = (end - at) / PPQ;
    let seconds = (beats * 60) / value;
    if (shape === 1 && next) {
      // The whole ramp lasts as long as its beats at the mean of its two tempos.
      const whole = ((next.at - at) / PPQ) * 60 / ((value + next.value) / 2);
      const rise = (next.value - value) / whole; // beats a minute, each second
      seconds = rise === 0 ? seconds : (Math.sqrt(value * value + 2 * rise * beats * 60) - value) / rise;
    }
    frame += Math.ceil(seconds * rate - 1e-6);
    if (end === tick) break;
  }
  return frame;
}

async function machine(rate, line) {
  const engine = (await WebAssembly.instantiate(wasm)).instance.exports;
  engine.start(rate);
  const put = (next) => {
    const numbers = numbersOf(next);
    new Float64Array(engine.memory.buffer, engine.plan_room(numbers.length), numbers.length).set(numbers);
    return Boolean(engine.apply());
  };
  const give = (channel, at = rate) => {
    if (!engine.loop_room(1, channel.length)) return false;
    new Float32Array(engine.memory.buffer, engine.loop_channel(0), channel.length).set(channel);
    return Boolean(engine.loop_take(at));
  };
  // The length first: asking for it writes the text.
  const why = () => { const length = engine.refusal(); return new TextDecoder().decode(new Uint8Array(engine.memory.buffer, engine.text(), length)); };
  const lights = [];
  const blocks = [];
  // Render some seconds more. Returns everything rendered so far, the left side: a sample's index is its frame.
  const run = (seconds) => {
    for (let n = Math.ceil((seconds * rate) / 128); n > 0; n -= 1) {
      engine.render(128);
      blocks.push(new Float32Array(engine.memory.buffer, engine.output(0), 128).slice());
      while (engine.next_light()) lights.push({ step: engine.light_step(), frame: engine.light_frame(), place: engine.place(), tempo: engine.tempo(), off: engine.off() });
    }
    const out = new Float32Array(128 * blocks.length);
    blocks.forEach((block, n) => out.set(block, 128 * n));
    return out;
  };
  put(line);
  return { engine, put, give, why, run, lights };
}

// A loop of `beats` beats recorded at `bpm`: a tone, or a short burst of noise on every sixteenth.
const framesOf = (rate, bpm, beats) => Math.round((beats * 60 / bpm) * rate);
const tone = (rate, hz) => Float32Array.from({ length: framesOf(rate, 100, 4) }, (_, n) => 0.5 * Math.sin((2 * Math.PI * hz * n) / rate));
function clicks(rate, bpm, beats) {
  const channel = new Float32Array(framesOf(rate, bpm, beats));
  let seed = 5;
  const noise = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 31 - 1; };
  for (let hit = 0; hit < 4 * beats; hit += 1) {
    const at = Math.floor((hit * channel.length) / (4 * beats));
    for (let n = 0, loud = 0.8; n < rate / 50; n += 1, loud *= 1 - 1 / (0.004 * rate)) channel[(at + n) % channel.length] += loud * noise();
  }
  return channel;
}
// The frames on which sound begins after exact silence, and those on which it gets loud after 40 ms that were not.
const beginnings = (x) => Array.from(x.keys()).filter((i) => i > 0 && x[i] !== 0 && x[i - 1] === 0);
function hits(x, rate) {
  const loud = 0.3 * loudest(x);
  const found = [];
  for (let i = 0, last = -Infinity; i < x.length; i += 1) {
    if (Math.abs(x[i]) > loud) { if (i - last > rate / 25) found.push(i); last = i; }
  }
  return found;
}
// The pitch of each tenth of a second, from where the signal goes up through nought.
function pitches(x, rate) {
  const found = [];
  for (let from = 0; from + rate / 10 <= x.length; from += rate / 10) {
    const ups = [];
    for (let i = from + 1; i < from + rate / 10; i += 1) if (x[i - 1] < 0 && x[i] >= 0) ups.push(i - x[i] / (x[i] - x[i - 1]));
    found.push(ups.length > 1 ? ((ups.length - 1) * rate) / (ups.at(-1) - ups[0]) : 0);
  }
  return found;
}

async function theEngine(rate) {
  const line = LINE();
  const round = frameOf(line, LENGTH, rate);
  const ms = (frames) => (frames * 1000) / rate;

  // The notes alone: eighths over the eight bars, and the first bar again.
  const notes = await machine(rate, line);
  notes.engine.levels(1, 0);
  notes.run(0.1);
  notes.engine.play();
  // To the middle of the first bar's last note, the second time round.
  const played = notes.run((round + frameOf(line, BAR - PPQ / 4, rate)) / rate);
  const began = notes.lights[0].frame;
  const heard = beginnings(played);
  // The voice's first sample is nought, as a saw's is, so the first sample that is not nought is the next one.
  const due = Array.from({ length: 72 }, (_, n) => began + Math.floor(n / 64) * round + frameOf(line, (n % 64) * (PPQ / 2), rate) + 1);
  const off = due.map((frame, n) => Math.abs(heard[n] - frame));
  check(`${rate} Hz: every note begins within a frame of where plain arithmetic puts it, over ramps, jumps and the round's end`,
    heard.length === due.length && Math.max(...off) <= 1, `${heard.length} notes of ${due.length}, at most ${Math.max(...off)} frames off, ${off.filter((x) => x === 0).length} on the frame`);
  // What an engine does that looks at its notes once a block.
  const late = heard.map((frame) => Math.ceil(frame / 128) * 128);
  check(`${rate} Hz: begun at the next edge of a block, that is noticed (deliberate break)`, Math.max(...due.map((frame, n) => Math.abs(late[n] - frame))) > 1, 'noticed');
  check(`${rate} Hz: the page is told the tempo that is played`, notes.lights.length > 300 && notes.lights.some(({ tempo }) => tempo > 138) && notes.lights.every(({ tempo }) => tempo >= 76 && tempo <= 139) && notes.engine.trouble() === 0,
    `${notes.lights.length} reports, ${Math.min(...notes.lights.map(({ tempo }) => tempo)).toFixed(1)} to ${Math.max(...notes.lights.map(({ tempo }) => tempo)).toFixed(1)} bpm`);

  // The loop alone, for three and a half bars: the ramp from 76 to 139, the jump to 88, and half a bar there.
  const part = frameOf(line, 3.5 * BAR, rate);
  const sine = await machine(rate, line);
  sine.give(tone(rate, 440));
  sine.engine.levels(0, 1);
  sine.run(0.1);
  sine.engine.play();
  const sung = sine.run(part / rate);
  const from = sine.lights[0].frame;
  const found = pitches(sung.subarray(from), rate);
  const [low, high] = [Math.min(...found), Math.max(...found)];
  check(`${rate} Hz: a loop that is a sine of 440 Hz stays at 440 Hz while the tempo goes from 76 to 139 and jumps to 88`, found.length > 60 && low > 440 * 0.995 && high < 440 * 1.005, `${low.toFixed(2)} to ${high.toFixed(2)} Hz in ${found.length} tenths of a second`);
  check(`${rate} Hz: and it is as loud as it was`, Math.abs(loudest(sung.subarray(from + rate)) - 0.5) < 0.05, loudest(sung.subarray(from + rate)).toFixed(3));

  const drum = await machine(rate, line);
  drum.give(clicks(rate, 100, 4));
  drum.engine.levels(0, 1);
  drum.run(0.1);
  drum.engine.play();
  const hit = hits(drum.run(part / rate - 0.05), rate);
  const start = drum.lights[0].frame;
  const away = Array.from({ length: 56 }, (_, n) => Math.abs(ms(hit[n] - start - frameOf(line, (n * PPQ) / 4, rate))));
  check(`${rate} Hz: every click of a loop is heard within 6 ms of where the tempo line puts it`, hit.length === 56 && Math.max(...away) <= 6, `${hit.length} clicks of 56, at most ${Math.max(...away).toFixed(2)} ms off`);
  // What a player does that has no stretch: the loop at its own tempo.
  const plain = Array.from({ length: 56 }, (_, n) => Math.abs(ms((n * framesOf(rate, 100, 4)) / 16 - frameOf(line, (n * PPQ) / 4, rate))));
  check(`${rate} Hz: played at its own tempo, that is noticed (deliberate break)`, Math.max(...plain) > 6, `${Math.max(...plain).toFixed(0)} ms off`);

  // Refused, and nothing is different.
  const wrong = [drum.put([point(BAR, 100)]), drum.put([point(0, 60)]), drum.put([point(0, 100), point(LENGTH, 100)]), drum.give(clicks(rate, 100, 4), rate + 1)];
  const said = drum.why();
  const before = drum.run(0).length;
  check(`${rate} Hz: what cannot be is refused in words, and the old line and loop play on`, wrong.every((taken) => !taken) && said === `the loop is at ${rate + 1} Hz and the device at ${rate} Hz` && loudest(drum.run(0.5).subarray(before)) > 0.2, said);
  drum.engine.stop();
  const stopped = drum.run(0).length;
  const rest = drum.run(1).subarray(stopped + rate / 4);
  check(`${rate} Hz: Stop falls silent`, loudest(rest) === 0 && drum.lights.at(-1).step === -1, loudest(rest).toFixed(5));
}

async function speed() {
  const { ms, samples } = await render(48000, 30, [{ plan: numbersOf(LINE()) }, { play: true }]);
  check('it is faster than it needs to be', ms < 15000 && samples.some((x) => x !== 0), `30 s took ${ms.toFixed(0)} ms, ${(ms / 300).toFixed(1)} % of one core`);
}

// ───────── hands ─────────

const EDGE = 9; // the free pixels around the lane
function placeOf(at, value) {
  const box = $('line').getBoundingClientRect();
  return [box.x + EDGE + (at / LENGTH) * (box.width - 2 * EDGE), box.bottom - EDGE - scale.place(value) * (box.height - 2 * EDGE)];
}
function drag(type, ...places) {
  const host = $('line');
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

// A WAV file of one channel: 16 bits, whole numbers.
function wav(rate, channel) {
  const bytes = new DataView(new ArrayBuffer(44 + 2 * channel.length));
  const text = (at, word) => [...word].forEach((letter, n) => bytes.setUint8(at + n, letter.charCodeAt(0)));
  text(0, 'RIFF'); bytes.setUint32(4, 36 + 2 * channel.length, true); text(8, 'WAVEfmt ');
  [[16, 16, 4], [20, 1, 2], [22, 1, 2], [24, rate, 4], [28, 2 * rate, 4], [32, 2, 2], [34, 16, 2]].forEach(([at, value, size]) => bytes[size === 4 ? 'setUint32' : 'setUint16'](at, value, true));
  text(36, 'data'); bytes.setUint32(40, 2 * channel.length, true);
  channel.forEach((x, n) => bytes.setInt16(44 + 2 * n, Math.round(32767 * Math.max(-1, Math.min(1, x))), true));
  return new Uint8Array(bytes.buffer);
}

function fits() {
  // As the page is when it is opened: the button that runs these checks lies below it.
  scrollTo(0, 0);
  const [wide, play, lane, loop] = [document.documentElement.scrollWidth, ...['play', 'line', 'wave'].map((id) => $(id).getBoundingClientRect())];
  const narrow = innerWidth <= 800;
  const together = !narrow || (play.top >= 0 && loop.bottom <= innerHeight && lane.height >= 150);
  check('the page is no wider than the screen, and on a phone Play, the tempo line and the loop are seen together', wide <= innerWidth && together,
    `${wide} of ${innerWidth} px wide; ${narrow ? `the loop ends at ${Math.round(loop.bottom)} of ${innerHeight}, the lane is ${Math.round(lane.height)} px high` : 'not a phone'}`);
}

async function onThePage() {
  fits();
  const first = example();
  check('the page begins with the line it comes with, and draws what the engine says', same(song, first) && trace.length === TRACE && trace[0] === 92 && Math.max(...trace) === 126 && $('tempo').textContent === '92.0', `${song.length} points, ${trace[0]} to ${Math.max(...trace)} bpm`);
  const count = song.length;
  drag('mouse', placeOf(5 * BAR + 100, 100), placeOf(5 * BAR + 300, 110), placeOf(5 * BAR + 500, 118.2));
  const made = pointOf(chosen);
  check('a press puts a point in, and the same hand moves it, on the grid and to a whole tempo', song.length === count + 1 && made.at === 5 * BAR + PPQ && made.value === 118, `tick ${made.at}, ${made.value} bpm`);
  drag('touch', placeOf(made.at, made.value), placeOf(made.at + PPQ, made.value), placeOf(made.at + 2 * PPQ, 80));
  check('a finger moves it', pointOf(chosen).at === made.at + 2 * PPQ && pointOf(chosen).id === made.id && pointOf(chosen).value === 80, `tick ${pointOf(chosen).at}, ${pointOf(chosen).value} bpm`);
  const shapes = [...$('shapes').querySelectorAll('button')];
  const held = [...trace];
  shapes[1].click();
  const middle = Math.round((TRACE * (pointOf(chosen).at + (6 * BAR - pointOf(chosen).at) / 2)) / LENGTH);
  check('a point holds its tempo or is a ramp to the next, and the line that is drawn shows it', shapes[1].ariaPressed === 'true' && held[middle] === 80 && trace[middle] > 95 && trace[middle] < 115, `${held[middle]} bpm, then ${trace[middle].toFixed(1)}`);
  drag('mouse', placeOf(pointOf(chosen).at, 80));
  drag('mouse', placeOf(pointOf(chosen).at, 80));
  check('two presses take it out', song.length === count && same(song, first), `${song.length} points`);
  // The line comes with a hold from the beginning and a ramp from the third bar to the fifth.
  drag('mouse', placeOf(3 * BAR, 100));
  const onRamp = pointOf(chosen).shape;
  $('out').click();
  drag('mouse', placeOf(BAR, 100));
  const onHold = pointOf(chosen).shape;
  $('out').click();
  check('a new point goes on as the line did there: on a ramp it is a ramp', onRamp === 1 && onHold === 0 && same(song, first), `${onRamp} on the ramp, ${onHold} on the hold`);
  // A hand that is taken away by the system, as when a call comes in: the line is as it was.
  const cancelled = (type, ...places) => {
    const send = (name, [x, y]) => $('line').dispatchEvent(new PointerEvent(name, { bubbles: true, cancelable: true, pointerId: 7, pointerType: type, clientX: x, clientY: y }));
    send('pointerdown', places[0]);
    for (const place of places.slice(1)) send('pointermove', place);
    const during = song.length;
    send('pointercancel', places.at(-1));
    return during;
  };
  const moving = cancelled('touch', placeOf(4 * BAR, 126), placeOf(4 * BAR + PPQ, 100));
  const movedBack = same(song, first);
  // A mouse puts the point in as it presses.
  const adding = cancelled('mouse', placeOf(BAR, 120), placeOf(BAR + PPQ, 110));
  check('a hand that is broken off leaves the line as it was', moving === count && movedBack && adding === count + 1 && same(song, first) && (chosen === null || Boolean(pointOf(chosen))), `${moving} and ${adding} points under the hand, ${song.length} after; back ${movedBack}, ${same(song, first)}; chosen ${chosen}`);

  // The first point: it moves up and down, and stays at the beginning.
  drag('mouse', placeOf(0, 92), placeOf(PPQ, 100), placeOf(2 * PPQ, 104));
  const moved = { ...song[0] };
  const offered = !$('out').disabled;
  $('out').click();
  drag('mouse', placeOf(0, 104));
  drag('mouse', placeOf(0, 104));
  check('the first point stays at the beginning and is not taken out', moved.at === 0 && moved.value === 104 && !offered && song.length === count && song[0].at === 0 && /first point stays/.test($('status').textContent), `at ${moved.at} with ${moved.value} bpm; ${$('status').textContent}`);
  drag('mouse', placeOf(7 * BAR + 2 * PPQ, 92));
  check('the last point leads nowhere, so it has no ramp to choose', shapes.every((button) => button.disabled), shapes.map((button) => button.disabled).join());

  // The keyboard.
  choose(null);
  $('line').focus();
  pressKey('ArrowRight');
  pressKey('ArrowRight');
  const from = pointOf(chosen);
  pressKey('ArrowUp');
  pressKey('ArrowRight', undefined, { shiftKey: true });
  const to = pointOf(chosen);
  check('arrows choose a point and move it', from && to && from.id === to.id && to.value > from.value && to.at === from.at + PPQ, `${from?.at}, ${from?.value} bpm to ${to?.at}, ${to?.value} bpm`);
  pressKey('Delete');
  check('Delete takes it out', song.length === count - 1 && !song.some(({ id }) => id === from.id), `${song.length} points`);
  const full = Array.from({ length: MOST }, (_, n) => point(n * PPQ, 100));
  change(full);
  drag('mouse', placeOf(20 * PPQ, 100));
  check('a line that is full takes no more points, and says so', song.length === MOST && /16 points/.test($('status').textContent), $('status').textContent);
  $('again').click();
  check('Start again brings the line back that it comes with', same(song, first) && chosen === null, `${song.length} points`);

  // The loop.
  const own = { ...about };
  check('it begins with its own loop, and says what that is', own.beats === 8 && Math.abs(own.tempo - 105) < 0.01 && /^Built-in loop: 8 beats at 105\.0 bpm of its own\.$/.test($('about').textContent) && $('own').disabled, $('about').textContent);
  await openFile(new File([wav(44100, clicks(44100, 120, 2))], 'two beats.wav'));
  check('a WAV file is read: its beats are the ones that put its tempo between 70 and 140, and the sound will run at its sample rate', about.beats === 2 && about.tempo === 120 && about.rate === 44100 && contextRate === 44100 && drums.channels.length === 1 && /^two beats\.wav: 2 beats at 120\.0 bpm/.test($('about').textContent) && !$('own').disabled,
    `${$('about').textContent} ${$('status').textContent}`);
  const was = $('about').textContent;
  await openFile(new File([new TextEncoder().encode('not a sound at all, but text')], 'notes.txt'));
  const notOne = $('status').textContent;
  await openFile(new File([wav(48000, new Float32Array(48000 * 30))], 'long.wav'));
  check('what is no loop is refused in words, and the loop stays', notOne === 'Not opened: notes.txt: not a WAV or AIFF file.' && /^Not opened: long\.wav: 30\.00 seconds; a loop of 1 to 32 beats/.test($('status').textContent) && $('about').textContent === was, `${notOne} ${$('status').textContent}`);
  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  await checkDropped();
  $('own').click();
  check('and the built-in loop comes back', about.beats === 8 && drums === null && $('own').disabled, $('about').textContent);

  $('wave').querySelector('[role=slider], [tabindex]')?.focus();
  check("the loop's picture takes no key and no hand", $('wave').inert && !$('wave').contains(document.activeElement), `inert ${$('wave').inert}`);

  const unnamed = [...document.querySelectorAll('main button, main input:not([hidden]), main select, [role=application], [role=slider]')].filter((one) => !one.ariaLabel && !one.getAttribute('aria-label') && !one.textContent && !one.labels?.length);
  check('every control has a name', !unnamed.length, `${unnamed.length} without`);
}

// Save gives the second round of the eight bars, as the audio thread plays it, also with another loop and other levels.
async function theFile() {
  for (const [name, prepare] of [
    ['the song', () => {}],
    ['with a loop from a file and the notes down', async () => { await openFile(new File([wav(44100, clicks(44100, 120, 2))], 'two beats.wav')); setDial('notes', 30); }],
  ]) {
    await prepare();
    const rate = drums?.rate ?? context?.sampleRate ?? 48000;
    const [left] = await wavSamples(await wavFile(32));
    const long = left.length;
    const { samples, lights } = await render(rate, (2 * long + 6000) / rate, [...first(), ...(drums ? [{ loop: drums }] : []), { play: true }]);
    checkLoop(name, left, samples, lights[0].frame + long);
  }
  $('own').click();
  setDial('notes', 80);
  await pressSave();
  check('Save says what the file is called', $('status').textContent === 'Saved tempo-track-8-bars.wav', $('status').textContent);
}

// The line is in the address.
async function theAddress() {
  await checkAddress(keep, written, () => { change([point(0, 100, 1), point(BAR, 88)]); }, [[0, 100], [0, 100, 0, 1], [0, 9999, 0], [0, 100, 7], [480, 100, 0], [0, 100, NaN], Array.from({ length: 51 }, (_, n) => [480 * (n / 3), 100, 0][n % 3])].map(numbersToText));
  $('again').click();
  const other = () => { const [a, b] = placeOf(3 * BAR, 100); drag('mouse', [a, b]); };
  await checkSteps(steps, [['New point', other], ['Hold to the next point', () => $('shapes').querySelector('[data-shape="0"]').click()], ['Point taken out', () => $('out').click()]], written);
}

// An ear at the engine's output, in the place of the loudspeaker.
function earOf({ context, node, volume }) {
  volume.disconnect();
  const ear = new AnalyserNode(context, { fftSize: 8192 });
  node.connect(ear).connect(new GainNode(context, { gain: 0 })).connect(context.destination);
  const samples = new Float32Array(ear.fftSize);
  const loud = () => { ear.getFloatTimeDomainData(samples); return loudest(samples); };
  // A tone has no silence in it: the quietest stretch of a moment is loud. A drum loop has silence between its hits.
  const steady = async () => { let least = 1; for (let n = 0; n < 20; n += 1) { ear.getFloatTimeDomainData(samples); least = Math.min(least, loudest(samples.subarray(0, 512))); await sleep(25); } return least; };
  return { loud, steady };
}

async function whileItPlays() {
  contextRate = undefined;
  const sound = await open();
  const now = sound.context;
  const { loud, steady } = earOf(sound);
  change([point(0, 76, 1), point(BAR, 139)]);
  $('play').click();
  check('Play is heard', await wait(() => loud() > 0.02), loud().toFixed(3));
  const seen = new Set();
  await wait(() => { seen.add($('tempo').textContent); return seen.size > 8; });
  check('the tempo that is shown moves with the ramp, and the bar is counted', seen.size > 8 && /^\d\.\d$/.test(barShown()) && / Now at \d+ % of its speed\.$/.test($('about').textContent), `${seen.size} tempos, bar ${barShown()}; ${$('about').textContent}`);
  setDial('notes', 0);
  setDial('drums', 0);
  check('both levels all the way down are silence', await wait(() => loud() < 1e-5, 3000), loud().toFixed(6));
  setDial('drums', 80);
  check('and the loop alone is heard again', await wait(() => loud() > 0.02), loud().toFixed(3));
  await openFile(new File([wav(now.sampleRate, tone(now.sampleRate, 440))], 'a tone.wav'));
  await sleep(400);
  const least = await steady();
  check('a loop of the same sample rate is taken while it plays, by the same engine', live?.context === now && playing && least > 0.2, `the quietest moment ${least.toFixed(3)}; ${$('status').textContent}`);
  const other = now.sampleRate === 48000 ? 44100 : 48000;
  await openFile(new File([wav(other, clicks(other, 100, 4))], 'other.wav'));
  check('a loop of another sample rate lets the sound go, and the next press starts it at that rate', !live && !playing && contextRate === other, `playing ${playing}, ${contextRate} Hz`);
  // Both levels are down when the new engine begins.
  setDial('drums', 0);
  $('play').click();
  const again = await wait(() => live?.context.sampleRate === other && lit >= 0, 5000);
  check('and it plays there, with the loop given to the new engine', again && playing && given === live, `${live?.context.sampleRate} Hz, light ${lit}`);
  const there = earOf(live);
  await sleep(600);
  const atNought = there.loud();
  setDial('drums', 80);
  check('a new engine begins with the levels that the page shows', atNought < 1e-5 && await wait(() => there.loud() > 0.02), `${atNought.toFixed(6)} with both down, then ${there.loud().toFixed(3)}`);
  await openFile(new File([wav(other, tone(other, 440))], 'a tone.wav'));
  await sleep(400);
  const asTone = await there.steady();
  $('own').click();
  await sleep(400);
  const asDrums = await there.steady();
  check('the built-in loop comes back while it plays', asTone > 0.2 && asDrums < 0.1 && await wait(() => there.loud() > 0.02), `the quietest moment ${asTone.toFixed(3)} with the tone, ${asDrums.toFixed(3)} after`);
  // What the page would never send: the engine on the audio thread refuses it too, and the page hears of that.
  const refused = async (loop) => { say(''); live.node.port.postMessage({ loop }); return wait(() => /refused/.test($('status').textContent)); };
  const tooLong = await refused({ rate: other, channels: [new Float32Array(2_640_001)] }); // a frame more than the engine has room for
  const wrongRate = await refused({ rate: other + 1, channels: [tone(other, 440)] });
  await sleep(300);
  const quietest = await there.steady();
  check('the audio thread refuses a loop that is too long or at another rate, and the loop it has plays on', tooLong && wrongRate && quietest < 0.1 && await wait(() => there.loud() > 0.02), `refused ${tooLong}, ${wrongRate}; ${$('status').textContent}`);
  const down = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: ' ' });
  const up = new KeyboardEvent('keyup', { bubbles: true, cancelable: true, key: ' ' });
  $('again').dispatchEvent(down);
  $('again').dispatchEvent(up);
  check('Space stops it, whatever has the focus, and the page shows the beginning', !playing && await wait(() => lit === -1 && barShown() === '1.1' && $('tempo').textContent === '76.0'), `bar ${barShown()}, ${$('tempo').textContent} bpm`);
  check('and Space neither scrolls the page nor presses the button it is on', down.defaultPrevented && up.defaultPrevented, `${down.defaultPrevented}, ${up.defaultPrevented}`);
  // A key that is held down says so again and again.
  $('again').dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: ' ', repeat: true }));
  check('a Space that is held down is one press', !playing, `playing ${playing}`);
  if (live) letGo();
  contextRate = undefined;
  $('own').click();
  setDial('notes', 80);
}

const mine = song; // what the page was opened with
async function checks() {
  $('again').click();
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
  choose(null);
  change(mine);
  if (drums) $('own').click();
}
