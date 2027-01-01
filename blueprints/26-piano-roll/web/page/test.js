// The piano roll's own checks: the engine without a loudspeaker, then hands on the real page.

const peak = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
const onset = (samples, from = 0) => samples.findIndex((x, n) => n >= from && Math.abs(x) > 1e-4);
const same = (a, b) => a.every((note, n) => Object.keys(note).every((name) => note[name] === b[n]?.[name])) && a.length === b.length;
const newest = () => notes().reduce((a, b) => (a.id > b.id ? a : b));
const takeAllBack = () => { while (stepName('undo')) history('undo'); };
const wait = async (what, ms = 4000) => {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(20)) if (what()) return true;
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
    if (notes().length === before.length) continue;
    // Further down it goes up by a key and gets longer, so nothing may be in its way there.
    if (before.some(({ key: other }) => other === newest().key + 1)) history('undo'); else at = [170, y];
  }
  const drawn = newest();
  check('a press draws a note on the grid', Boolean(at) && drawn.start % gridTicks() === 0 && drawn.length === gridTicks(), `key ${drawn.key} at tick ${drawn.start}`);
  check('and it is the one that is chosen', chosen.length === 1 && chosen[0] === drawn.id, `${chosen}`);
  // The drag takes the note by its beginning, because its right end would make it longer, and on a narrow screen a new
  // note is only a few pixels wide. A press on the ruler says in which step of the grid a place is.
  const [was, step] = [begins, (x) => (mouse([x, -12]), begins)];
  let left = at[0];
  while (left > 0 && step(left - 1) === drawn.start) left -= 1;
  roll.mark(begins = was);
  const take = [left + 1, at[1]];
  mouse(take, [take[0] + 20, take[1]], [take[0] + 60, take[1] - 40]);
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

// ───────── MIDI files ─────────

// A file as another program might write it: a track with the tempo, and a track of `notes`, each [tick, length, key], 96 ticks a beat.
function midi(tempo, notes) {
  const number = (value, bytes) => Array.from({ length: bytes }, (_, n) => (value >> (8 * (bytes - 1 - n))) & 255);
  const wait = (ticks) => (ticks < 128 ? [ticks] : [...wait(ticks >> 7).map((b) => b | 128), ticks & 127]);
  const track = (events) => {
    const bytes = events.flatMap(([ticks, ...event]) => [...wait(ticks), ...event]);
    return [77, 84, 114, 107, ...number(bytes.length, 4), ...bytes]; // MTrk
  };
  const end = [0, 255, 47, 0];
  const keys = notes.flatMap(([tick, length, key]) => [[tick, 0x90, key, 90], [tick + length, 0x80, key, 0]]).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  let at = 0;
  const events = keys.map(([tick, ...event]) => { const ticks = tick - at; at = tick; return [ticks, ...event]; });
  return Uint8Array.from([77, 84, 104, 100, ...number(6, 4), ...number(1, 2), ...number(2, 2), ...number(96, 2), // MThd
    ...track([[0, 255, 81, 3, ...number(Math.round(60e6 / tempo), 3)], end]), ...track([...events, end])]);
}

async function drop(bytes, name) {
  const dataTransfer = new DataTransfer();
  dataTransfer.items.add(new File([bytes], name));
  const at = $('status').textContent = '';
  const event = new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer });
  host.dispatchEvent(event);
  await wait(() => $('status').textContent !== at);
  return event.defaultPrevented ? $('status').textContent : 'the browser would leave the page';
}

// What Save gives to the browser, without a file on this computer.
async function saved() {
  const { click } = HTMLAnchorElement.prototype;
  let link;
  HTMLAnchorElement.prototype.click = function () { link = this; };
  try { $('saveFile').click(); } finally { HTMLAnchorElement.prototype.click = click; }
  return { name: link.download, bytes: new Uint8Array(await (await fetchBlob(link.href)).arrayBuffer()) };
}
const fetchBlob = (address) => new Promise((done, failed) => {
  const request = new XMLHttpRequest();
  Object.assign(request, { responseType: 'blob', onload: () => done(request.response), onerror: failed });
  request.open('GET', address);
  request.send();
});
const withoutIds = () => JSON.stringify(notes().map(({ id, ...note }) => note));
const asks = () => !dispatchEvent(new Event('beforeunload', { cancelable: true }));

async function files() {
  const example = notes();
  const tune = withoutIds();
  check('a page with nothing new in it can be left', !asks(), `asks: ${asks()}`);
  make(() => desk.add(0, gridTicks(), 100, 100));
  desk.set_tempo(97);
  changed();
  const before = asks();
  const changedTune = withoutIds();
  const file = await saved();
  check('it asks before new notes are lost, and no longer once they are saved', before && !asks(), `${before}, then ${asks()}`);
  check('Save gives a MIDI file', new TextDecoder().decode(file.bytes.subarray(0, 4)) === 'MThd' && file.name === 'piano-roll.mid', `${file.name}, ${file.bytes.length} bytes`);

  takeAllBack();
  let told = await drop(file.bytes, 'my tune.MID');
  check('Open brings back what was saved', withoutIds() === changedTune && desk.tempo() === 97 && Number($('tempo').value) === 97, told);
  check('and is one step', stepName('undo') === 'Open' && $('undo').title === 'Open', stepName('undo'));
  history('undo');
  check('Undo after it brings the old notes back', same(notes(), example) && withoutIds() === tune && !stepName('undo'), `${notes().length} notes, ${desk.tempo()} bpm`);
  check('Save takes the name of the file that was opened', (await saved()).name === 'my tune.mid', $('status').textContent);
  await drop(file.bytes, '.mid');

  // Two beats at 96 ticks: the engine counts its own.
  told = await drop(midi(140, [[0, 96, 60], [192, 48, 67]]), 'two.mid');
  const two = notes().map(({ start, length, key }) => [start / PPQ, length / PPQ, key].join(' ')).join(', ');
  check('a file with other ticks and two tracks', two === '0 1 60, 2 0.5 67' && desk.tempo() === 140 && told === 'two.mid: 2 notes', `${told}: ${two}`);

  const here = withoutIds();
  const steps = stepName('undo');
  const refused = [];
  for (const [bytes, name] of [[file.bytes.slice(0, -9), 'cut.mid'], [new TextEncoder().encode('not music'), 'words.mid'], [new Uint8Array(), 'empty.mid'], [midi(120, []), 'no notes.mid'], [new Uint8Array(2 ** 20 + 1), 'large.mid'],
    [midi(120, Array.from({ length: 1100 }, (_, n) => [6 * Math.floor(n / 10), 5, 40 + (n % 10)])), 'many.mid']]) {
    refused.push(await drop(bytes, name));
  }
  check('a file that is no good changes nothing, and it says why', refused.every((why) => why.startsWith('Not opened: ')) && new Set(refused).size === 5 && withoutIds() === here && stepName('undo') === steps, refused.join(' | '));
  const huge = hugeFile('huge.mid');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  checkDragged(() => document.body.classList.contains('dropping'));
  check('the page and the engine take the same size', desk.file_room(MOST_BYTES) > 0 && desk.file_room(MOST_BYTES + 1) === 0, `${MOST_BYTES} bytes`);

  // Twenty bars with a note each.
  told = await drop(midi(120, Array.from({ length: 20 }, (_, bar) => [384 * bar, 96, 60])), 'long.mid');
  check('of a file that is too long it takes sixteen bars, and says what it left out', notes().length === 16 && told.startsWith('long.mid: 16 notes. Left out: ') && /4/.test(told), told);
  check('a file that was only opened can be left again', !asks(), `asks: ${asks()}`);
  make(() => desk.add(0, gridTicks(), 101, 100));
  await drop(midi(120, [[0, 96, 61]]), 'over new notes.mid');
  check('but not if new notes went for it, which only Undo still has', asks(), `asks: ${asks()}`);
  takeAllBack();
  check('back at the example, the page can be left', same(notes(), example) && !asks(), `asks: ${asks()}`);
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
  // One note in the last of sixteen bars.
  await drop(midi(120, [[15 * 384, 96, 60]]), 'late.mid');
  const opened = await wait(() => level() < 1e-4, 3000);
  history('undo');
  check('a file that is opened while it plays is what is heard', opened && await wait(() => level() > 0.02), `silent ${opened}, then level ${level().toFixed(3)}`);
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
  await files();
  await whileItPlays();
  await stopWhileItStarts();
}

function restore() {
  takeAllBack();
  choose([]);
}
