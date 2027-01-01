// The checks of tracks from disk.

const RATE = 48000;

// A WAV file of 16 bits and one channel. Track k is a step function that says its own place: each 100 ms has another level.
// So what is heard tells the frame it is from.
const levelAt = (track, frame) => ((Math.floor(frame / 4800) * 7 + track * 5) % 31) + 1;
function stairs(name, track, seconds, rate = RATE) {
  const size = Math.round(seconds * rate);
  const samples = Int16Array.from({ length: size }, (_, n) => levelAt(track, n) * 256);
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 2 * size, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 1, true);
  header.setUint16(22, 1, true);
  header.setUint32(24, rate, true);
  header.setUint32(28, 2 * rate, true);
  header.setUint16(32, 2, true);
  header.setUint16(34, 16, true);
  word(36, 'data');
  header.setUint32(40, 2 * size, true);
  return new File([header, samples], name);
}

async function until(what, ms = 5000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
const pressKey = (key, target = document.body) => target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key }));
const says = () => $('status').textContent;

function goTo(seconds) {
  $('place').value = seconds;
  $('place').dispatchEvent(new Event('input'));
  $('place').dispatchEvent(new Event('change'));
}

// The engine's own sound, before the volume.
function listenTo() {
  const ear = new AnalyserNode(live.context, { fftSize: 2048 });
  live.node.connect(ear);
  const wave = new Float32Array(2048);
  return () => {
    ear.getFloatTimeDomainData(wave);
    return wave;
  };
}

async function theFiles() {
  const [a, b] = [stairs('track 10.wav', 1, 60), stairs('track 2.wav', 0, 60)];
  await openFiles([a, b]);
  check('files are tracks, in the order of their names', tracks.map(({ name }) => name).join() === 'track 2,track 10' && frames === 60 * RATE, $('length').textContent);
  const kept = tracks;
  const many = Array.from({ length: 25 }, (_, n) => stairs(`${n}.wav`, n, 0.1));
  for (const [what, files, part] of [
    ['one that is no sound', [new File(['ID3 not a sound this app reads'], 'song.mp3')], 'song'],
    ['two sample rates', [stairs('a.wav', 0, 1), stairs('b.wav', 0, 1, 44100)], '44100 Hz'],
    ['25 files', many, '25 files'],
    ['an empty file', [new File([], 'empty.wav')], 'empty'],
  ]) {
    await openFiles(files);
    check(`${what}: refused, and the tracks stay`, says().includes(part) && tracks === kept, says());
  }

  // Files of 3 GB. Only the slices that are asked for may be read: a whole hour would not fit into the page.
  let most = 0;
  const huge = Array.from({ length: 3 }, (_, n) => {
    const file = stairs(`huge ${n}.wav`, n, 1);
    const slice = file.slice.bind(file);
    Object.defineProperty(file, 'size', { value: 3e9 });
    for (const way of ['arrayBuffer', 'bytes', 'text', 'stream']) file[way] = () => { throw new Error('all of it was asked for'); };
    file.slice = (from, to) => { most = Math.max(most, to - from); return slice(from, to); };
    return file;
  });
  await openFiles(huge);
  check('a file of 3 GB opens, and only its header is read', tracks[0]?.name === 'huge 0' && most <= 65536, `${$('read').textContent}; at most ${most} bytes at once`);
  await checkDropped();
}

async function together() {
  const files = [0, 1, 2].map((n) => stairs(`${n}.wav`, n, 60));
  await openFiles(files);
  $('play').click();
  await open();
  const wave = listenTo();
  // The sum of the three at a frame of the song. Between two stairs all of the wave has one value.
  const sumAt = (frame) => [0, 1, 2].reduce((sum, track) => sum + levelAt(track, frame) / 128, 0);
  const steady = () => { const now = wave(); return now.every((x) => x === now[0]) && now[0] > 0 ? now[0] : undefined; };
  const heardAt = (at) => {
    const now = steady();
    return now !== undefined && [-4800, 0, 4800, 9600].some((off) => Math.abs(sumAt(Math.max(0, at + off)) - now) < 1e-6);
  };
  check('three files are heard together, to the bit', await until(() => moving && heardAt(here())), `level ${wave()[0].toFixed(4)} at ${(here() / RATE).toFixed(1)} s`);
  const [from, began] = [here(), performance.now()];
  await sleep(1000);
  const went = (here() - from) / RATE / ((performance.now() - began) / 1000);
  check('the time goes with the sound', Math.abs(went - 1) < 0.05, `${went.toFixed(2)} seconds in a second`);

  goTo(40);
  const there = await until(() => going === undefined && here() > 40 * RATE && heardAt(here()));
  check('a jump: all three are heard from there', there, `${$('placeText').textContent}, level ${wave()[0].toFixed(4)}`);
  await sleep(300);
  check('and only a part of the files was read', bytesRead < 0.4 * files.reduce((sum, { size }) => sum + size, 0), $('read').textContent);

  rows[1].button.click();
  const without = await until(() => { const now = steady(); const at = here(); return now !== undefined && [-4800, 0, 4800, 9600].some((off) => Math.abs((levelAt(0, at + off) + levelAt(2, at + off)) / 128 - now) < 1e-6); });
  check('a muted track is not heard, the others are', without && rows[1].button.ariaPressed === 'false', `level ${wave()[0].toFixed(4)}`);
  rows[1].button.click();
  check('and it comes back on its frame', await until(() => heardAt(here())), `level ${wave()[0].toFixed(4)}`);

  pressKey(' ');
  check('Space stops it', await until(() => !moving && wave().every((x) => x === 0)) && !playing, `at ${$('placeText').textContent}`);
  goTo(58);
  pressKey(' ');
  check('at the end it stops by itself', await until(() => playing && moving) && await until(() => !playing, 6000) && here() === 0, `at ${$('placeText').textContent}`);
}

async function aLateDisk() {
  await openDemo();
  check('the song that comes with it: 24 tracks of an hour', tracks.length === 24 && clock(frames) === '1:00:00', $('read').textContent);
  $('play').click();
  await open();
  const wave = listenTo();
  const loud = () => wave().reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  await until(() => moving && loud() > 0.01);
  const began = performance.now();
  goTo(1800);
  const jumped = await until(() => going === undefined && here() > 1800 * RATE);
  check('a jump to the middle of the hour', jumped, `heard after ${(performance.now() - began).toFixed(0)} ms`);
  await sleep(2500);
  const late = () => rows.filter(({ late: words }) => words.textContent).length;
  check('no track is late', late() === 0 && rows.every(({ button }) => !button.classList.contains('empty')), `${late()} of 24`);
  // The deliberate break: with a disk that needs 60 ms for each quarter of a second, 24 tracks are too many.
  setDial('slow', 60);
  const ran = await until(() => late() > 0, 12000);
  check('a disk that is too slow: the page says which tracks are late', ran, `${late()} of 24`);
  setDial('slow', 0);
  const back = await until(() => rows.every(({ button }) => !button.classList.contains('empty')), 5000);
  check('and when it is fast again, all come back', back && playing, `${rows.filter(({ button }) => button.classList.contains('empty')).length} still away`);

  // One file that cannot be read any more.
  const { read } = tracks[3];
  tracks[3].read = async () => { throw new Error('gone'); };
  const told = await until(() => says().startsWith(tracks[3].name));
  await until(() => rows[3].button.classList.contains('empty'));
  await sleep(500);
  check('a file that is gone: it is named, and the others play on', told && rows.filter(({ button }) => button.classList.contains('empty')).length === 1 && playing, says());
  tracks[3].read = read;
  goTo(600);
  check('and the next jump tries it again', await until(() => going === undefined && here() > 600 * RATE && !rows[3].button.classList.contains('empty')), $('placeText').textContent);
  $('play').click();
}

async function checks() {
  checkClock();
  $('volume').value = 0;
  setLevel();
  await theFiles();
  await together();
  await aLateDisk();
  await openDemo();
  // Not from the beginning, so that every Play has to send the engine to a place first.
  goTo(10);
  await stopWhileItStarts();
}

const restore = () => { setDial('slow', 0); };
