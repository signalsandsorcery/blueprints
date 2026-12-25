// ───────────────────────── the files ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to look at the files. Here it is also
// the disk of the song that comes with the app.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const MOST_TRACKS = 24;
const AT_A_TIME = 65536; // bytes, while a header is read
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes())).replace(/^it: /, '');

// { name, size, read(from, count), head, frames, muted }: `read` gives some of its bytes, `head` is all in front of its sound.
let tracks = [];
let rate = 48000;
let frames = 0; // of the longest one
let bytesRead = 0;
let busy = false; // files are being looked at

const fromFile = (file) => ({
  name: file.name.replace(/\.[^.]*$/, ''),
  size: file.size,
  read: async (from, count) => new Uint8Array(await file.slice(from, from + count).arrayBuffer()),
});
const fromDemo = (track) => ({
  name: desk.paper_name(track) && deskText(),
  size: desk.paper_bytes(track),
  read: async (from, count) => {
    const at = desk.read_paper(track, from, count);
    return new Uint8Array(desk.memory.buffer, at, count).slice();
  },
});

// Reads a file's header, which is some thousand bytes, and nothing else of it.
async function lookAt({ size, read, ...track }) {
  const file = desk.file(size);
  let head = new Uint8Array();
  for (let found = desk.look_at(file); found !== 1; found = desk.look_at(file)) {
    if (found < 0) throw new Error(deskText());
    const from = desk.needs_from(file);
    if (from !== head.length || from + AT_A_TIME > desk.piece_bytes()) throw new Error('its sound begins too far inside the file');
    let bytes;
    try {
      bytes = await read(from, Math.min(AT_A_TIME, size - from));
    } catch {
      throw new Error('it cannot be read');
    }
    // The address first: asking for it can move the memory.
    const room = desk.room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
    if (!bytes.length || !desk.known(file, from, bytes.length)) throw new Error('it cannot be read');
    head = Uint8Array.from([...head, ...bytes]);
  }
  return { ...track, size, read, head, rate: desk.file_rate(file), frames: desk.file_frames(file), muted: false };
}

async function openTracks(chosen) {
  if (busy || !chosen.length) return false;
  busy = true;
  let title = '';
  try {
    if (chosen.length > MOST_TRACKS) throw new Error(`${chosen.length} files, and there is room for ${MOST_TRACKS} tracks`);
    const looked = [];
    for (const track of chosen) {
      title = `${track.name}: `;
      looked.push(await lookAt(track));
      const [first] = looked;
      if (looked.at(-1).rate !== first.rate) throw new Error(`${looked.at(-1).rate} Hz, and ${first.name} has ${first.rate} Hz. Tracks that play together need one rate`);
    }
    opened(looked);
    return true;
  } catch (error) {
    say(`Not opened: ${title}${error.message}.`);
    return false;
  } finally {
    desk.no_files();
    busy = false;
  }
}

function opened(looked) {
  halt();
  // The new files get a new engine, at their own sample rate. Then the old one's memory is free again.
  if (live) letGo();
  tracks = looked;
  rate = contextRate = looked[0].rate;
  frames = Math.max(...looked.map((track) => track.frames));
  bytesRead = looked.reduce((sum, { head }) => sum + head.length, 0);
  place = { at: 0, frame: 0 };
  going = undefined;
  showTracks();
  showRead();
}

const openFiles = async (files) => {
  // By their names, because a browser gives them in any order.
  const all = [...files].sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }));
  if (await openTracks(all.map(fromFile))) say('Press Play.');
};

// ───────────────────────── the disk ─────────────────────────

// The engine asks for a piece of a file when it needs one. The disk brings one after the other. With "Slow the disk" each
// one takes that much longer.
let disk = Promise.resolve();

function bring({ want, start, bytes }, running, track) {
  disk = disk.then(async () => {
    if (live !== running) return;
    let piece = new Uint8Array(); // which says that it cannot be read
    try {
      piece = await track.read(start, bytes);
    } catch {
      say(`${track.name} cannot be read here. The others play on.`);
    }
    const extra = Number($('slow').value);
    if (extra) await new Promise((done) => setTimeout(done, extra));
    if (live !== running) return;
    bytesRead += piece.length;
    // `tend`: no press has caused this message.
    running.node.port.postMessage({ piece: { track: want, from: start, bytes: piece.buffer }, tend: true }, [piece.buffer]);
  });
}

// What the engine says besides where it is: what it needs from the disk, and ten times a second how much is there.
function engineSays(message) {
  if (message.want !== undefined) bring(message, live, tracks[message.want]);
  else if (message.ahead) showThere(message);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the files' headers when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let going; // where a jump goes that is not heard yet
let given; // the sound that has the tracks

function hand({ node: { port } }) {
  for (const { size, head } of tracks) port.postMessage({ track: { size, head } });
  port.postMessage({ complete: tracks.map(({ muted }) => muted) });
}

async function press() {
  if (busy || !frames) return;
  if (playing) return halt();
  setPlaying(true);
  const mine = presses;
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return; // The shared part has said why.
  }
  // Another press came while the sound began. The last one speaks to the engine.
  if (mine !== presses || live !== running) return;
  if (given !== running) {
    hand(running);
    given = running;
    const at = going ?? place.at;
    if (at > 0) send({ jump: Math.round(at) });
  }
  send({ play: true });
  requestAnimationFrame(follow);
}

function halt() {
  if (!playing) return;
  place = { ...place, at: here() };
  setPlaying(false);
  // Not by send(), which waits a moment: when other files are opened, the sound is let go of right after this.
  live?.node.port.postMessage({ play: false });
}

// The frame of the song that is heard now.
function here() {
  if (!moving || !live || !readings.length) return Math.max(0, place.at);
  const heard = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  return Math.min(Math.max(0, place.at + Math.max(0, heard - place.frame)), frames);
}

// The shared part calls this when a report of the engine is heard: from now on it is this place.
function light(step, report) {
  const over = playing && moving && report && step < 0 && report.at <= 0 && place.at > frames - rate;
  moving = Boolean(report) && step > 0;
  if (report) {
    place = report;
    if (going !== undefined && Math.abs(report.at - going) < rate / 2) going = undefined;
  }
  if (over) setPlaying(false); // The song has ended. The next Play begins it again.
  animate();
}

function jump(at) {
  if (!frames) return;
  at = Math.round(Math.min(Math.max(at, 0), frames - 1));
  if (live && given === live) {
    going = at;
    send({ jump: at });
  }
  if (!playing) {
    [place, going] = [{ ...place, at }, undefined];
  }
  animate();
}

function mute(n) {
  tracks[n].muted = !tracks[n].muted;
  rows[n].button.ariaPressed = !tracks[n].muted;
  if (live && given === live) send({ mute: [n, tracks[n].muted] });
}

// ───────────────────────── showing ─────────────────────────

function clock(at) {
  const [seconds, two] = [Math.floor(at / rate + 1e-6), (n) => String(n).padStart(2, '0')];
  const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60];
  return hours ? `${hours}:${two(minutes)}:${two(seconds % 60)}` : `${minutes}:${two(seconds % 60)}`;
}

const megabytes = (bytes) => (bytes < 1e9 ? `${(bytes / 1e6).toFixed(1)} MB` : `${(bytes / 1e9).toFixed(1)} GB`);

let rows = [];
function showTracks() {
  rows = tracks.map(({ name }, n) => {
    const [button, title, late, bar] = ['button', 'span', 'small', 'i'].map((tag) => document.createElement(tag));
    button.className = 'track';
    button.title = title.textContent = name;
    button.ariaPressed = true;
    button.append(title, late, bar);
    button.onclick = () => mute(n);
    return { button, late, bar };
  });
  $('tracks').replaceChildren(...rows.map(({ button }) => button));
  const { ceil } = Math;
  $('place').max = ceil(frames / rate) - 1;
  $('length').textContent = `${tracks.length === 1 ? 'One track' : `${tracks.length} tracks`}, ${clock(frames)}`;
  held = false;
  showPlace();
}

// `ahead` and `late` in seconds and frames, for each track.
function showThere({ ahead, late }) {
  rows.forEach(({ button, late: text, bar }, n) => {
    bar.style.setProperty('--there', Math.min((ahead[n] ?? 0) / 2, 1).toFixed(3));
    const ends = tracks[n].frames - here() < rate / 2;
    button.classList.toggle('empty', playing && !ends && ahead[n] < 0.02);
    const words = late[n] ? `late ${(late[n] / rate).toFixed(1)} s` : '';
    if (text.textContent !== words) text.textContent = words;
  });
  showRead();
}

function showRead() {
  const size = tracks.reduce((sum, track) => sum + track.size, 0);
  const words = `${megabytes(size)} on the disk, ${megabytes(bytesRead)} of it read so far`;
  if ($('read').textContent !== words) $('read').textContent = words;
}

let held = false; // a finger is on the place
const dial = bindSlider($('place'), $('placeText'), { unit: '', format: (seconds) => clock(seconds * rate), onInput: () => { held = true; } });
const showPlace = () => { if (!held) dial.show(Math.floor((going ?? here()) / rate)); };

// Every picture while something moves.
let painting = false;
function animate() {
  if (painting) return;
  painting = true;
  requestAnimationFrame(function draw() {
    showPlace();
    painting = playing || moving;
    if (painting) requestAnimationFrame(draw);
  });
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
  animate();
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

const by = (seconds) => jump((going ?? here()) + seconds * rate);
$('play').onclick = press;
$('back').onclick = () => by(-10);
$('on').onclick = () => by(10);
// It goes there when the finger lifts, not at every place on the way.
const there = () => {
  held = false;
  jump(Number($('place').value) * rate);
};
$('place').onchange = there;
// A finger that comes back to where it began changes nothing, and then there is no `change`. WebKit has none for a tap either.
let before;
$('place').onpointerdown = () => { before = $('place').value; };
$('place').onpointerup = () => setTimeout(() => {
  if (held && $('place').value !== before) there();
  held = false;
});
bindSlider($('volume'), $('volumeText'), { unit: '%', home: 80, onInput: setLevel }).show(80);
bindSlider($('slow'), $('slowText'), { unit: 'ms', home: 0, onInput: () => {} }).show(0);
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = async () => {
  await openFiles($('chooser').files);
  $('chooser').value = '';
};

const KEYS = { ' ': press, ArrowLeft: () => by(-10), ArrowRight: () => by(10), Home: () => jump(0) };
function typed(event) {
  if (event.altKey || event.ctrlKey || event.metaKey || !Object.hasOwn(KEYS, event.key)) return;
  // A slider keeps its own keys, except Space, which means nothing to it.
  if (event.target.matches('input') && event.key !== ' ') return;
  // Space presses the button that has the focus.
  if (event.key === ' ' && event.target.matches('button, summary')) return;
  event.preventDefault();
  if (event.type === 'keydown' && !event.repeat) KEYS[event.key]();
}
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  openFiles(event.dataTransfer.files);
});

// Something to hear at once: 24 tracks of an hour, which are made up while they are read.
const openDemo = () => openTracks(Array.from({ length: desk.open_demo() }, (_, n) => fromDemo(n)));
if (await openDemo()) say('Press Play, then go anywhere in the hour.');
