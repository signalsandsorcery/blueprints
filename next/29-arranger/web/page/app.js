// ───────────────────────── the song ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to read files, hold the document
// and save.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

const RATE = 48000; // every sound is brought to this rate when it is read
const TRACKS = 5;

// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const store = {
  get(key) { try { return localStorage.getItem(`arranger.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`arranger.${key}`, value); } catch { /* a private window */ } },
};

let clips = []; // as they are in the document
let heard = []; // the same ones, with the fades they have where two overlap
let version = 0; // counts the changes, for what is drawn
let chosen = 0; // the number of a clip
let unsaved = false;
let busy = false; // a file is being read or written

function numbers(ofHeard = false) {
  const count = desk.pack(ofHeard);
  return new Float64Array(desk.memory.buffer, desk.packed(), count).slice();
}

function listed(from) {
  return Array.from({ length: from.length / 11 }, (_, n) => {
    const [id, track, start, sound, first, frames, gain, rise, before, fall, after] = from.subarray(11 * n, 11 * n + 11);
    return { id, track, start, sound, first, frames, end: start + frames, gain, rise, before, fall, after };
  });
}

const clip = (id = chosen) => clips.find((one) => one.id === id);

// After every change: read the document again, draw it, and let the engine play it.
function changed() {
  [clips, heard] = [listed(numbers()), listed(numbers(true))];
  if (!clip()) chosen = 0;
  version += 1;
  unsaved = true;
  levelling = 0;
  // At most one for each picture: a drag makes many.
  if (live && given === live) tell(() => ({ plan: numbers() }));
  showSong();
}

const names = {};
function nameOf(id) {
  if (!names[id]) {
    desk.sound_name(id);
    names[id] = deskText();
  }
  return names[id];
}

async function readSound(file) {
  if (file.size > 2 ** 30) throw new Error('it is larger than 1 GB');
  const bytes = new Uint8Array(await file.arrayBuffer());
  // The address first: asking for it can move the memory.
  const room = desk.file_room(bytes.length);
  new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  if (!desk.open_file()) throw new Error(deskText());
  for (let since = performance.now(); desk.read_piece();) {
    if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
  }
  const id = desk.take_sound();
  if (!id) throw new Error(deskText());
  names[id] = file.name.replace(/\.\w+$/, '');
  return id;
}

// Read files and place them one behind the other.
async function addFiles(files, track, at = here()) {
  if (busy) return;
  busy = true;
  const refused = [];
  try {
    for (const file of files) {
      say(`Reading ${file.name}`);
      try {
        const id = await readSound(file);
        showSounds();
        if (live && given === live) handSounds(live);
        placeSound(id, track, at);
        if (clip()) at = clip().end;
      } catch (error) {
        refused.push(`Not added: ${file.name}: ${error.message}.`);
      }
    }
  } finally {
    busy = false;
  }
  say(refused.join(' '));
}

function placeSound(sound, track, at = here()) {
  at = snapTo(at);
  const end = at + desk.sound_frames(sound);
  // With no track named, the first one that is free there.
  const free = (one) => !clips.some((c) => c.track === one && c.start < end && c.end > at);
  track ??= Math.max(0, [...Array(TRACKS).keys()].findIndex(free));
  const id = desk.place_sound(sound, track, at);
  if (!id) return say('There is no room for it there.');
  chosen = id;
  changed();
  if (end > view[1]) showAll();
}

async function wavFile(bits) {
  if (!desk.save(bits)) throw new Error('it could not be written');
  const parts = [];
  let since = performance.now();
  do {
    parts.push(new Uint8Array(desk.memory.buffer, desk.saved(), desk.saved_bytes()).slice());
    if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
  } while (desk.save_piece());
  return new Blob(parts, { type: 'audio/wav' });
}

async function save() {
  if (busy) return;
  if (!desk.length()) return say('There is nothing to save yet.');
  busy = true;
  const saved = version;
  try {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(await wavFile(24));
    link.download = 'arrangement.wav';
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    if (version === saved) unsaved = false;
    const down = -20 * Math.log10(desk.saved_gain());
    say(`Saved as ${link.download}${down ? `. It was too loud for a file, so all of it is ${down.toFixed(1)} dB lower` : ''}`);
  } catch (error) {
    say(`Not saved: ${error.message}`);
  } finally {
    busy = false;
  }
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty; it is given the song when Play is pressed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let place = { at: 0, frame: 0 }; // what was heard last
let moving = false; // whether it moves on from there
let given; // the sound that has the song
let handed = 0; // how many sounds it has
let again = store.get('again') === 'true';
let loudUntil = 0;

function handSounds({ node: { port } }) {
  const most = desk.piece_frames();
  while (handed < desk.sounds()) {
    const id = ++handed;
    const [channels, frames] = [desk.sound_channels(id), desk.sound_frames(id)];
    port.postMessage({ expect: [id, channels, frames] });
    // This many frames at a time, because the audio thread copies them between two callbacks.
    for (let at = 0; at < frames; at += most) {
      const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
        desk.memory.buffer, desk.sound_samples(id, channel) + 4 * at, Math.min(most, frames - at)).slice());
      port.postMessage({ piece }, piece.map((channel) => channel.buffer));
    }
    port.postMessage({ complete: true });
  }
}

async function press() {
  if (playing) return halt();
  if (!desk.length()) return say('Place a sound first.');
  setPlaying(true);
  const mine = presses;
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return; // The shared part has said why.
  }
  if (mine !== presses || live !== running) return;
  if (given !== running) {
    handed = 0;
    handSounds(running);
    given = running;
    send({ plan: numbers(), again });
  }
  if (place.at >= desk.length()) place.at = 0;
  send({ play: Math.round(place.at) });
  requestAnimationFrame(follow);
}

function halt() {
  if (!playing) return;
  place = { ...place, at: here() };
  moving = false;
  setPlaying(false);
  if (live) send({ play: false });
}

// The frame of the song that is heard now.
function here() {
  if (!moving || !live || !readings.length) return place.at;
  const now = (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;
  // At the end it turns back, and the report of that comes a picture later.
  return Math.min(Math.max(desk.length(), place.at), place.at + Math.max(0, now - place.frame));
}

// The shared part calls this when a report of the engine is heard: from now on it is this place.
function light(step, report) {
  if (!report || !playing) {
    moving = false;
    return;
  }
  if (report.loud) loudUntil = performance.now() + 900;
  place = report;
  moving = step > 0;
  if (report.ended) setPlaying(false);
  animate();
}

function seek(at) {
  at = Math.max(0, Math.round(at));
  if (playing && at >= desk.length()) halt();
  if (playing) send({ play: at });
  else place = { ...place, at };
  paint();
}

// ───────────────────────── changing ─────────────────────────

function cut() {
  const at = Math.round(here());
  const one = clip();
  const inside = one && one.start < at && at < one.end;
  const id = desk.cut(inside ? chosen : 0, at);
  if (!id) return say('Nothing to cut here. Put the line on a clip, not where two fade into each other.');
  chosen = id;
  changed();
}

function repeat() {
  const id = desk.repeat(chosen);
  if (!id) return;
  chosen = id;
  changed();
  if (clip().end > view[1]) showAll();
}

function remove() {
  if (desk.delete(chosen)) changed();
}

const undo = () => { if (desk.undo()) changed(); };
const redo = () => { if (desk.redo()) changed(); };

// The chosen clip by keys: some steps of the grid, or some tracks.
function nudge(steps, tracks) {
  const one = clip();
  if (!one || !desk.grab(chosen, 0)) return;
  const step = snapStep() || beat() / 100;
  desk.drag(steps ? Math.round((Math.round(one.start / step) + steps) * step) - one.start : 0, tracks);
  desk.release();
  changed();
}

function choose(id) {
  chosen = id;
  version += 1;
  showSong();
}

function chooseNext(by) {
  if (!clips.length) return;
  const now = clips.findIndex((one) => one.id === chosen);
  choose(clips[now < 0 ? 0 : (now + by + clips.length) % clips.length].id);
}

// ───────────────────────── showing ─────────────────────────

const beat = () => (60 * RATE) / tempo;
const snapStep = () => +$('snap').value * beat();
const snapTo = (at) => Math.max(0, Math.round(snapStep() ? Math.round(at / snapStep()) * snapStep() : at));

let tempo = 120;
let view = [0, 1]; // the frames that are shown
const farthest = () => Math.max(desk.length() * 1.5, 32 * beat());

function look(from, long) {
  long = Math.min(Math.max(long, RATE / 100), farthest());
  from = Math.min(Math.max(from, 0), farthest() - long);
  view = [from, from + long];
  paint();
}
const showAll = () => look(0, Math.max(desk.length() * 1.06, 16 * beat()));
function zoom(by, share = 0.5) {
  const long = view[1] - view[0];
  look(view[0] + long * share * (1 - by), long * by);
}

const barAndBeat = (at) => {
  const beats = at / beat() + 1e-6;
  return `${Math.floor(beats / 4) + 1}.${Math.floor(beats % 4) + 1}`;
};
const seconds = (at) => `${Math.floor(at / RATE / 60)}:${(Math.floor((at / RATE) * 10) / 10 % 60).toFixed(1).padStart(4, '0')}`;
const decibels = (gain) => Math.round(40 * Math.log10(gain)) / 2;

const HUES = [28, 350, 265, 205, 165, 95, 225, 310, 60];
const hue = (sound) => HUES[(sound - 1) % HUES.length];

const canvas = $('canvas');
const RULER = 26; // CSS pixels
const lane = () => (canvas.clientHeight - RULER) / TRACKS;

// The level of a clip at one of its frames, from its fades alone.
function faded(one, at) {
  const up = one.rise ? Math.min(1, (at + one.before) / one.rise) : 1;
  const down = one.fall ? Math.min(1, (one.frames - at + one.after) / one.fall) : 1;
  return Math.max(0, up * down);
}

function drawLanes(own, width, height, scale, x) {
  const [tall, ruler] = [lane() * scale, RULER * scale];
  own.fillStyle = '#171b20';
  for (let n = 0; n < TRACKS; n += 2) own.fillRect(0, ruler + n * tall, width, tall);
  const each = x(beat()) - x(0);
  // As many lines as can be told apart.
  let apart = [1, 4, 16, 64, 256].find((beats) => beats * each > 9 * scale) ?? 1024;
  for (let n = Math.ceil(view[0] / beat() / apart) * apart; n * beat() < view[1]; n += apart) {
    own.fillStyle = n % 4 ? '#ffffff0a' : '#ffffff1c';
    own.fillRect(Math.round(x(n * beat())), n % 4 ? ruler : ruler * 0.6, scale, height);
  }
  own.fillStyle = '#929ba6';
  own.font = `${11 * scale}px system-ui, sans-serif`;
  apart = [4, 16, 64, 256].find((beats) => beats * each > 34 * scale) ?? 1024;
  for (let n = Math.ceil(view[0] / beat() / apart) * apart; n * beat() < view[1]; n += apart) {
    own.fillText(String(n / 4 + 1), x(n * beat()) + 4 * scale, 15 * scale);
  }
}

function drawClip(own, one, sounding, width, scale, x) {
  const [left, right] = [x(one.start), x(one.end)];
  if (right < 0 || left > width) return;
  const [tall, colour] = [lane() * scale, hue(one.sound)];
  const top = RULER * scale + one.track * tall + 2 * scale;
  const high = tall - 4 * scale;
  own.fillStyle = `hsl(${colour} 38% 30% / .82)`;
  own.beginPath();
  own.roundRect(left, top, Math.max(right - left, 2 * scale), high, 5 * scale);
  own.fill();

  // The wave as it is heard, with its level and its fades.
  const from = Math.max(0, Math.floor(left));
  const count = Math.min(width, Math.ceil(x(sounding.end))) - from;
  if (count > 0) {
    const each = (view[1] - view[0]) / width;
    const start = view[0] + from * each - one.start;
    const at = (frame) => Math.round(Math.min(Math.max(one.first + frame, 0), one.first + one.frames));
    const points = new Float32Array(desk.memory.buffer, desk.view(one.sound, at(start), at(start + count * each), count), 2 * count);
    const middle = top + high / 2 + 5 * scale;
    own.fillStyle = `hsl(${colour} 70% 74%)`;
    for (let n = 0; n < count; n++) {
      const size = one.gain * faded(sounding, start + n * each) * (high / 2 - 6 * scale) * 1.6;
      const [low, up] = [points[2 * n], points[2 * n + 1]].map((y) => Math.min(Math.max(y * size, 8 * scale - high / 2), high / 2 - 7 * scale));
      own.fillRect(from + n, middle - up, 1, Math.max(scale, up - low));
    }
  }

  own.save();
  own.beginPath();
  own.rect(left, top, right - left, high);
  own.clip();
  own.strokeStyle = '#ffffff99';
  own.lineWidth = scale;
  own.beginPath();
  if (sounding.rise > sounding.before) {
    own.moveTo(left, top + high);
    own.lineTo(x(one.start + sounding.rise - sounding.before), top);
  }
  if (sounding.fall > sounding.after) {
    own.moveTo(x(sounding.end - sounding.fall + sounding.after), top);
    own.lineTo(x(sounding.end), top + high);
  }
  own.stroke();
  own.fillStyle = '#fffffff0';
  own.font = `500 ${11.5 * scale}px system-ui, sans-serif`;
  own.fillText(nameOf(one.sound), Math.max(left, 0) + 7 * scale, top + 14 * scale);
  own.restore();

  if (one.id !== chosen) return;
  own.strokeStyle = '#ffffff';
  own.lineWidth = 2 * scale;
  own.beginPath();
  own.roundRect(left + scale, top + scale, right - left - 2 * scale, high - 2 * scale, 5 * scale);
  own.stroke();
  // Handles that a finger can find: the ends, and in the corners the fades.
  own.fillStyle = '#ffffff';
  for (const edge of [left, right]) {
    own.beginPath();
    own.roundRect(edge - 3 * scale, top + high / 2 - 9 * scale, 6 * scale, 18 * scale, 3 * scale);
    own.fill();
  }
  for (const frame of fadeEnds(one)) {
    own.beginPath();
    own.arc(x(frame), top + 3 * scale, 5 * scale, 0, 7);
    own.fill();
  }
}

const fadeEnds = (one) => [one.start + one.rise - one.before, one.end - one.fall + one.after];

// What does not change while it plays is drawn once, on a canvas of its own.
let picture = { key: '' };
function still(width, height, scale, x) {
  const key = [version, tempo, ...view, width, height].join();
  if (picture.key !== key) {
    const made = new OffscreenCanvas(width, height);
    const own = made.getContext('2d');
    drawLanes(own, width, height, scale, x);
    clips.forEach((one, n) => drawClip(own, one, heard[n], width, scale, x));
    picture = { key, made };
  }
  return picture.made;
}

function paint() {
  const scale = devicePixelRatio || 1;
  const [width, height] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (!width || !height) return;
  if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  const at = here();
  const x = (frame) => ((frame - view[0]) / (view[1] - view[0])) * width;
  context.drawImage(still(width, height, scale, x), 0, 0);
  context.fillStyle = '#ffb765';
  context.fillRect(x(at) - scale, 0, 2 * scale, height);
  context.beginPath();
  context.moveTo(x(at) - 7 * scale, 0);
  context.lineTo(x(at) + 7 * scale, 0);
  context.lineTo(x(at), 10 * scale);
  context.fill();
  const [now, loud] = [barAndBeat(at), performance.now() < loudUntil];
  if ($('time').textContent !== now) $('time').textContent = now;
  $('clock').textContent = loud ? 'Too loud' : seconds(at);
  $('clock').classList.toggle('loud', loud);
}

// Every picture while something moves.
let painting = false;
function animate() {
  if (painting) return;
  painting = true;
  requestAnimationFrame(function draw() {
    // It turns the page when the line leaves it, but not under a hand.
    const at = here();
    if (moving && !drag && (at >= view[1] || at < view[0])) look(at, view[1] - view[0]);
    paint();
    painting = playing || moving || performance.now() < loudUntil;
    if (painting) requestAnimationFrame(draw);
  });
}

function showSong() {
  const one = clip();
  $('chosen').textContent = one
    ? `${nameOf(one.sound)}: track ${one.track + 1}, bar ${barAndBeat(one.start)} to ${barAndBeat(one.end)}`
    : 'Press a clip to choose it. Drag it to move it';
  $('repeat').disabled = $('delete').disabled = $('level').disabled = !one;
  $('cut').disabled = $('clear').disabled = !clips.length;
  if (!levelling) clipLevel.show(one ? decibels(one.gain) : 0);
  for (const [id, redone] of [['undo', false], ['redo', true]]) {
    const there = desk.step_name(redone);
    $(id).disabled = !there;
    $(id).title = there ? `${redone ? 'Redo' : 'Undo'}: ${deskText()}` : '';
  }
  paint();
}

function showSounds() {
  $('sounds').replaceChildren(...Array.from({ length: desk.sounds() }, (_, n) => {
    const made = document.createElement('button');
    const [mark, label] = [document.createElement('i'), document.createElement('span')];
    mark.style.setProperty('--own', `hsl(${hue(n + 1)} 60% 62%)`);
    label.textContent = nameOf(n + 1);
    made.append(mark, label);
    carry(made, n + 1);
    return made;
  }));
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

const [MOVE, BEGINNING, END, FADE_IN, FADE_OUT] = [0, 1, 2, 3, 4];
let drag; // what a finger or the mouse does on the timeline

function pointed(event) {
  const box = canvas.getBoundingClientRect();
  const x = event.clientX - box.left;
  const y = event.clientY - box.top;
  const each = (view[1] - view[0]) / box.width;
  const track = Math.floor((y - RULER) / lane());
  return { x, y, each, frame: view[0] + x * each, track: Math.min(Math.max(track, 0), TRACKS - 1), above: y < RULER };
}

// The clip under a pointer, and what of it: the chosen one first, and then the one that is drawn on top.
function under({ x, y, each, track, frame, above }, reach) {
  if (above) return undefined;
  const near = (at) => Math.abs((at - view[0]) / each - x) <= reach;
  const high = y - RULER - track * lane();
  for (const one of [clip(), ...clips.toReversed()]) {
    if (!one || one.track !== track) continue;
    const wide = one.frames / each > 4 * reach;
    if (one.id === chosen && wide && high < reach + 8) {
      const [up, down] = fadeEnds(one);
      if (near(up)) return { one, hold: FADE_IN };
      if (near(down)) return { one, hold: FADE_OUT };
    }
    if (wide && near(one.start)) return { one, hold: BEGINNING };
    if (wide && near(one.end)) return { one, hold: END };
    if (frame >= one.start && frame < one.end) return { one, hold: MOVE };
  }
  return undefined;
}
const reachOf = (event) => (event.pointerType === 'mouse' ? 7 : 18);

const CURSORS = ['grab', 'ew-resize', 'ew-resize', 'pointer', 'pointer'];
$('timeline').onpointerdown = (event) => {
  if (event.button || drag) return;
  $('timeline').setPointerCapture(event.pointerId);
  const from = pointed(event);
  drag = { id: event.pointerId, from, view, ...under(from, reachOf(event)), moved: false };
  if (from.above) seek(from.frame);
  else if (drag.one && drag.one.id !== chosen) choose(drag.one.id);
};
$('timeline').onpointermove = (event) => {
  const now = pointed(event);
  if (!drag) {
    const found = under(now, reachOf(event));
    $('timeline').style.cursor = found ? CURSORS[found.hold] : '';
    return;
  }
  if (event.pointerId !== drag.id) return;
  const { from, one, hold } = drag;
  const far = Math.hypot(now.x - from.x, now.y - from.y) > (event.pointerType === 'mouse' ? 3 : 8);
  if (!drag.moved && !far) return;
  if (!drag.moved && one) desk.grab(one.id, hold);
  drag.moved = true;
  if (from.above) {
    if (!playing) seek(now.frame);
  } else if (one) {
    const by = (now.x - from.x) * from.each;
    // The end that moves goes to the grid. Fades are free.
    const edge = [one.start, one.start, one.end][hold];
    desk.drag(edge === undefined ? Math.round(by) : snapTo(edge + by) - edge, hold === MOVE ? now.track - from.track : 0);
    changed();
  } else {
    look(drag.view[0] - (now.x - from.x) * from.each, drag.view[1] - drag.view[0]);
  }
};
$('timeline').onpointerup = (event) => {
  if (!drag || event.pointerId !== drag.id) return;
  const { from, one, moved } = drag;
  drag = undefined;
  if (moved && one) {
    desk.release();
    changed();
  } else if (moved && from.above) seek(pointed(event).frame);
  else if (!moved && !one && !from.above) {
    choose(0);
    seek(from.frame);
  }
};
$('timeline').onpointercancel = () => {
  if (drag?.moved && drag.one) {
    desk.cancel();
    changed();
  }
  drag = undefined;
};
$('timeline').addEventListener('wheel', (event) => {
  // Up and down without a key scrolls the page, as everywhere.
  if (!event.ctrlKey && !event.metaKey && !event.shiftKey && Math.abs(event.deltaY) > Math.abs(event.deltaX)) return;
  event.preventDefault();
  const { frame, each } = pointed(event);
  if (event.ctrlKey || event.metaKey) zoom(1.01 ** event.deltaY, (frame - view[0]) / (view[1] - view[0]));
  else look(view[0] + (event.deltaX + (event.shiftKey ? event.deltaY : 0)) * each, view[1] - view[0]);
}, { passive: false });

// A sound can be pressed, and carried onto a track.
function carry(made, sound) {
  let from;
  let ghost;
  const over = () => {
    ghost?.remove();
    from = ghost = undefined;
  };
  made.onpointerdown = (event) => { if (!event.button) from = event; };
  made.onpointermove = (event) => {
    if (!from || (!ghost && Math.hypot(event.clientX - from.clientX, event.clientY - from.clientY) < 8)) return;
    if (!ghost) {
      made.setPointerCapture(event.pointerId);
      ghost = Object.assign(document.createElement('div'), { className: 'ghost', textContent: nameOf(sound) });
      document.body.append(ghost);
    }
    ghost.style.left = `${event.clientX}px`;
    ghost.style.top = `${event.clientY}px`;
  };
  made.onpointerup = (event) => {
    const carried = ghost;
    over();
    if (!carried) return;
    // The click that follows is not a press.
    made.dataset.carried = 'yes';
    setTimeout(() => delete made.dataset.carried);
    const box = canvas.getBoundingClientRect();
    const inside = event.clientX > box.left && event.clientX < box.right && event.clientY > box.top && event.clientY < box.bottom;
    if (inside) placeSound(sound, pointed(event).track, pointed(event).frame);
  };
  made.onpointercancel = over;
  made.onclick = () => { if (!made.dataset.carried) placeSound(sound); };
}

// While the slider moves, all of it is one step: the level before is taken back first. Not after any other change in between,
// or that change would be taken back.
let levelling = 0; // the clip whose level is the last step
const clipLevel = bindSlider($('level'), $('levelText'), {
  unit: 'dB', home: 0, onInput: (value) => {
    if (levelling && levelling === chosen) desk.undo();
    const done = desk.set_level(chosen, value);
    changed();
    levelling = done ? chosen : 0;
  },
});
for (const over of ['change', 'pointerup', 'pointercancel']) $('level').addEventListener(over, () => { levelling = 0; });

function setAgain() {
  again = !again;
  store.set('again', again);
  if (live && given === live) send({ again });
  $('again').ariaPressed = again;
}

const KEYS = {
  ' ': press,
  c: cut,
  r: repeat,
  Delete: remove,
  Backspace: remove,
  ',': () => chooseNext(-1),
  '.': () => chooseNext(1),
  ArrowLeft: () => seek(Math.max(0, here() - beat())),
  ArrowRight: () => seek(here() + beat()),
  Home: () => seek(0),
  '+': () => zoom(0.7),
  '-': () => zoom(1 / 0.7),
  Escape: () => choose(0),
};
const WITH_SHIFT = {
  ArrowLeft: () => nudge(-1, 0),
  ArrowRight: () => nudge(1, 0),
  ArrowUp: () => nudge(0, -1),
  ArrowDown: () => nudge(0, 1),
};
function typed(event) {
  let does;
  if (event.ctrlKey || event.metaKey) {
    if (event.key.toLowerCase() === 'z') does = event.shiftKey ? redo : undo;
    else if (event.key === 'y') does = redo;
  } else if (!event.altKey) does = (event.shiftKey && WITH_SHIFT[event.key]) || (Object.hasOwn(KEYS, event.key) && KEYS[event.key]);
  // A field keeps its own keys, except Space, which means nothing to a slider or a number.
  if (!does || event.target.matches('select') || (event.target.matches('input') && event.key !== ' ')) return;
  event.preventDefault();
  if (event.type === 'keydown' && !drag && !(event.repeat && event.key === ' ')) does();
}

$('play').onclick = press;
$('again').onclick = setAgain;
$('again').ariaPressed = again;
$('undo').onclick = undo;
$('redo').onclick = redo;
$('cut').onclick = cut;
$('repeat').onclick = repeat;
$('delete').onclick = remove;
$('clear').onclick = () => { if (desk.clear()) changed(); };
$('closer').onclick = () => zoom(0.6);
$('wider').onclick = () => zoom(1 / 0.6);
$('all').onclick = showAll;
$('save').onclick = save;
$('tempo').onchange = () => {
  tempo = Math.min(Math.max(+$('tempo').value || 120, 40), 240);
  $('tempo').value = tempo;
  showSong();
};
$('volume').value = store.get('volume') ?? 80;
bindSlider($('volume'), $('volumeText'), {
  unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); },
});
$('add').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  addFiles([...$('chooser').files]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('dragover', (event) => { event.preventDefault(); $('drop').hidden = false; });
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').hidden = true; });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').hidden = true;
  // Onto a track, or anywhere else: then it goes to the line.
  const on = canvas.contains(event.target) ? pointed(event) : {};
  addFiles([...event.dataTransfer.files], on.track, on.frame);
});
addEventListener('beforeunload', (event) => { if (unsaved) event.preventDefault(); });
new ResizeObserver(paint).observe(canvas);

// Something to work on at once. It is made here, by the same module.
desk.demo_song();
showSounds();
changed();
unsaved = false;
showAll();
say('Press Play, and move a clip while it plays.');
