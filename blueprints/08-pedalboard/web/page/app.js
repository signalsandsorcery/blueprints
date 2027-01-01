// ───────────────────────── the sound ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here, to read files and to say which
// pedals there are.
const { instance: { exports: desk } } = await WebAssembly.instantiate(wasm);

// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));
const deskText = () => new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), desk.text_bytes()));

const store = {
  get(key) { try { return localStorage.getItem(`pedalboard.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`pedalboard.${key}`, value); } catch { /* a private window */ } },
};

let name = '';
let rate = 48000;
let frames = 0;
let busy = false; // a file is being read

function takeSound(title) {
  [name, rate, frames] = [title, desk.rate(), desk.frames()];
  if (live && given === live) hand(live);
  $('name').textContent = `${name}, ${(frames / rate).toFixed(1)} s`;
  for (const button of $('sounds').children) button.ariaPressed = button.textContent === name;
}

const MOST_BYTES = 2 ** 30;
async function openFile(file) {
  if (!file || busy) return;
  busy = true;
  say(`Reading ${file.name}`);
  try {
    const bytes = await fileBytes(file, MOST_BYTES);
    // The address first: asking for it can move the memory.
    const room = desk.file_room(bytes.length);
    new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
    if (!desk.open_file()) throw new Error(deskText());
    for (let since = performance.now(); desk.read_piece();) {
      if (performance.now() - since > 12) { await breathe(); since = performance.now(); }
    }
    takeSound(file.name);
    say('');
  } catch (error) {
    say(`Not opened: ${file.name}: ${error.message}.`);
  } finally {
    busy = false;
  }
}

function takeDemo(number) {
  if (busy) return;
  desk.demo_sound(number);
  takeSound(deskText());
}

// ───────────────────────── the board ─────────────────────────

// Which pedals there are and what they can do, as the engine tells it. Knob 0 is the switch.
const pedals = [];
for (let pedal = 0; desk.pedal(pedal); pedal++) {
  const title = deskText();
  const knobs = [];
  for (let knob = 1; desk.knob(pedal, knob); knob++) {
    const [label, unit] = deskText().split('\n');
    knobs.push({ label, unit, least: desk.knob_least(pedal, knob), most: desk.knob_most(pedal, knob), home: desk.knob_home(pedal, knob) });
  }
  pedals.push({ title, knobs });
}
const homeOf = ({ knobs }) => [1, ...knobs.map(({ home }) => home)];

let order = pedals.map((_, pedal) => pedal); // from the sound to the loudspeaker
let settings = pedals.map(homeOf);

function remember() {
  store.set('board', JSON.stringify({ order, settings }));
}
function recall() {
  try {
    const kept = JSON.parse(store.get('board'));
    const same = (list, like) => Array.isArray(list) && list.length === like.length;
    if (!kept || !same(kept.order, order) || !order.every((pedal) => kept.order.includes(pedal))) return;
    if (!same(kept.settings, settings) || !kept.settings.every((one, n) => same(one, settings[n]) && one.every(Number.isFinite))) return;
    ({ order, settings } = kept);
  } catch { /* it was written by something else */ }
}

// The board before each change, so that every one of them can be taken back.
const UNDO = 200;
let before = [];
let turning; // the knob that a hand is on: all of one turn is one change
const boardNow = () => JSON.stringify({ order, settings });
function keep(was) {
  if (was !== boardNow()) before = [...before, was].slice(-UNDO);
  $('undo').disabled = !before.length;
}

function undo() {
  if (!before.length || held) return;
  ({ order, settings } = JSON.parse(before.pop()));
  turning = undefined;
  takeBoard();
  keep(boardNow());
  say('Back to how it was before');
}

// The whole board is another one.
function takeBoard() {
  turned.clear();
  showAll();
  tend(first()[0]);
  remember();
}

const allSettings = () => settings.flatMap((one, pedal) => one.map((value, knob) => [pedal, knob, value]));

const turned = new Map(); // what the engine has not been told of yet
function turn(pedal, knob, value) {
  const was = boardNow();
  settings[pedal][knob] = value;
  const hand = knob ? `${pedal}.${knob}` : undefined; // a switch is pressed, not turned
  if (hand === undefined || hand !== turning) keep(was);
  turning = hand;
  turned.set(`${pedal}.${knob}`, [pedal, knob, value]);
  tell(() => {
    const set = [...turned.values()];
    turned.clear();
    return { set };
  });
  remember();
}

// A new order takes the engine two steps with a short fade after each. It takes them between two callbacks, when it is
// asked to.
let tending;
let tendUntil = 0;
function tend(message) {
  live?.node.port.postMessage(message);
  tendUntil = performance.now() + 500;
  tending ??= setInterval(() => {
    // Once more also when the time is over: a page that is not looked at gets here only once a second.
    live?.node.port.postMessage({ tend: true });
    if (performance.now() > tendUntil) { clearInterval(tending); tending = undefined; }
  }, 20);
}

function setOrder(next, still, was = boardNow()) {
  order = next;
  turning = undefined;
  keep(was);
  showOrder(still);
  tend({ arrange: order });
  remember();
}

// One place earlier (−1) or later (1).
function step(pedal, way) {
  const at = order.indexOf(pedal);
  if (at + way < 0 || at + way >= order.length) return;
  const next = order.filter((one) => one !== pedal);
  next.splice(at + way, 0, pedal);
  setOrder(next, pedal);
  say(`${pedals[pedal].title} is number ${at + way + 1}`);
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The sound follows at the first press.
const first = () => [{ set: allSettings(), arrange: order }];
const level = () => ($('volume').value / 100) ** 2;

let given; // the engine that has the sound

function hand({ node: { port } }) {
  const [channels, most] = [desk.channels(), desk.piece_frames()];
  port.postMessage({ expect: [rate, channels, frames] });
  // This many frames at a time, because the audio thread copies them between two callbacks.
  for (let at = 0; at < frames; at += most) {
    const piece = Array.from({ length: channels }, (_, channel) => new Float32Array(
      desk.memory.buffer, desk.sound_samples(channel) + 4 * at, Math.min(most, frames - at)).slice());
    port.postMessage({ piece }, piece.map((channel) => channel.buffer));
  }
  port.postMessage({ complete: true });
}

async function press() {
  if (busy) return;
  setPlaying(!playing);
  const mine = presses;
  if (playing) requestAnimationFrame(follow);
  try {
    const running = await open(); // still inside the press, which is when a browser allows sound
    if (given !== running) {
      hand(running);
      given = running;
    }
    if (mine !== presses) return; // another press came while the sound was starting
    send({ play: playing });
    tend({ tend: true });
  } catch { /* the shared part has said why */ }
}

// The shared part calls this when another sixteenth of the sound is heard.
function light(at) {
  [...$('place').children].forEach((mark, n) => mark.classList.toggle('lit', n === at));
}

// ───────────────────────── a file ─────────────────────────

// The open sound once through the board, and two seconds for an echo to ring out, at the sound's own sample rate. It is made
// here and not on the audio thread, so the sound goes on meanwhile.
async function wavFile(bits) {
  if (!desk.start(rate)) throw new Error(`the engine does not run at ${rate} Hz`);
  for (const [pedal, knob, value] of allSettings()) desk.set(pedal, knob, value);
  desk.arrange(...[0, 1, 2, 3].map((n) => order[n] ?? -1));
  if (!desk.save(bits)) throw new Error('the engine cannot play it');
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making || busy || held) return;
  making = true;
  const file = `${name.replace(/\.[^.]*$/, '')} with pedals.wav`;
  say('Making the file');
  try {
    saveFile(await wavFile(24), file);
    say(`Saved ${file}`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}

// ───────────────────────── showing ─────────────────────────

const made = (tag, className, ...children) => {
  const element = document.createElement(tag);
  element.className = className;
  element.append(...children);
  return element;
};

const boxes = pedals.map(({ title, knobs }, pedal) => {
  const grip = made('h3', '', title);
  const mover = (way, sign, where) => {
    const button = made('button', 'move', sign);
    button.ariaLabel = `Move ${title} ${where}`;
    button.onclick = () => step(pedal, way);
    return button;
  };
  const [earlier, later] = [mover(-1, '‹', 'nearer to the sound'), mover(1, '›', 'nearer to the loudspeaker')];
  const dials = knobs.map(({ label, unit, least, most, home }, n) => {
    const id = `p${pedal}k${n + 1}`;
    const text = made('label', '', label);
    text.htmlFor = id;
    const output = made('output', '');
    output.htmlFor = id;
    const input = made('input', '');
    Object.assign(input, { id, type: 'range', min: least, max: most, step: most - least > 1000 ? 100 : most - least > 200 ? 5 : 1 });
    input.ariaLabel = `${title} ${label}`;
    const dial = bindSlider(input, output, { unit, home, onInput: (value) => turn(pedal, n + 1, value) });
    // Taken and let go: what comes next is another change.
    for (const event of ['pointerdown', 'change']) input.addEventListener(event, () => { turning = undefined; }, true);
    return { ...dial, element: made('div', 'dial', text, output, input) };
  });
  const foot = made('button', 'foot');
  foot.ariaLabel = title;
  foot.onclick = () => flip(pedal);
  const box = made('article', 'pedal', made('header', '', earlier, grip, later), ...dials.map(({ element }) => element), foot);
  box.dataset.pedal = pedal;
  grip.onpointerdown = (event) => lift(event, pedal, grip);
  return { box, dials, foot, earlier, later };
});

function flip(pedal) {
  turn(pedal, 0, settings[pedal][0] ? 0 : 1);
  showPedal(pedal);
}

function showPedal(pedal) {
  const { box, dials, foot } = boxes[pedal];
  const on = settings[pedal][0] > 0;
  dials.forEach((dial, n) => dial.show(settings[pedal][n + 1]));
  box.classList.toggle('off', !on);
  foot.ariaPressed = on;
  foot.textContent = on ? 'On' : 'Off';
}

// Put the boxes in their order. The one that stands still is not taken out of the page, so that it keeps the focus and the
// finger that holds it: the others go around it.
function showOrder(still = order[0]) {
  const fixed = boxes[still].box;
  if (!fixed.isConnected) $('board').append(fixed);
  const at = order.indexOf(still);
  const there = [...$('board').children].map((box) => +box.dataset.pedal);
  if (`${there}` !== `${order}`) {
    for (const pedal of order.slice(0, at)) fixed.before(boxes[pedal].box);
    for (const pedal of order.slice(at + 1)) $('board').append(boxes[pedal].box);
  }
  order.forEach((pedal, n) => {
    boxes[pedal].earlier.disabled = n === 0;
    boxes[pedal].later.disabled = n === order.length - 1;
  });
  const [drive, echo] = [order.indexOf(1), order.indexOf(3)];
  $('after').ariaPressed = drive < echo;
  $('before').ariaPressed = drive > echo;
}

function showAll() {
  pedals.forEach((_, pedal) => showPedal(pedal));
  showOrder();
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

let held; // { id, pedal, x, y, off, before }

// Take a pedal off the board. You hear the others while you carry it.
function lift(event, pedal, grip) {
  if (event.button || held) return;
  grip.setPointerCapture(event.pointerId);
  held = { id: event.pointerId, pedal, x: event.clientX, y: event.clientY, moved: false, before: order, board: boardNow() };
  grip.onpointermove = carry;
  grip.onpointerup = () => putDown(grip);
  grip.onpointercancel = () => putDown(grip, held.before);
}

function carry(event) {
  if (event.pointerId !== held?.id) return;
  const { box } = boxes[held.pedal];
  if (!held.moved) {
    if (Math.hypot(event.clientX - held.x, event.clientY - held.y) < 6) return;
    held.moved = true;
    box.classList.add('lifted');
    tend({ arrange: order.filter((one) => one !== held.pedal) });
  }
  const upright = getComputedStyle($('board')).flexDirection === 'column';
  const [side, long, point] = upright ? ['top', 'height', event.clientY] : ['left', 'width', event.clientX];
  // Its place is after every other pedal whose middle the pointer has passed.
  const others = order.filter((one) => one !== held.pedal);
  const at = others.filter((one) => {
    const where = boxes[one].box.getBoundingClientRect();
    return where[side] + where[long] / 2 < point;
  }).length;
  if (order.indexOf(held.pedal) !== at) {
    const rests = () => { box.style.transform = ''; return box.getBoundingClientRect(); };
    const was = rests();
    order = others.toSpliced(at, 0, held.pedal);
    showOrder(held.pedal);
    const now = rests();
    // The page has moved it by this much, so it is carried back under the pointer.
    held.x += now.left - was.left;
    held.y += now.top - was.top;
  }
  box.style.transform = `translate(${event.clientX - held.x}px, ${event.clientY - held.y}px) rotate(1.5deg)`;
}

function putDown(grip, back) {
  grip.onpointermove = grip.onpointerup = grip.onpointercancel = null;
  const { pedal, moved, board } = held;
  held = undefined;
  if (!moved) return;
  const { box } = boxes[pedal];
  box.classList.remove('lifted');
  box.classList.add('gliding');
  box.style.transform = '';
  setTimeout(() => box.classList.remove('gliding'), 200);
  setOrder(back ?? order, pedal, board);
}

// Put the echo directly before the drive, or at the end.
function echoGoes(before) {
  const next = order.filter((one) => one !== 3);
  next.splice(before ? next.indexOf(1) : next.length, 0, 3);
  setOrder(next);
}

function startOver() {
  const was = boardNow();
  order = pedals.map((_, pedal) => pedal);
  settings = pedals.map(homeOf);
  turning = undefined;
  keep(was);
  takeBoard();
  if (was !== boardNow()) say('Undo brings your board back.');
}

function typed(event) {
  if (event.type === 'keyup') {
    if (event.key === ' ') event.preventDefault();
    return;
  }
  if (event.altKey || event.ctrlKey || event.metaKey) return;
  if (event.key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat) press();
  } else if (!event.repeat && order[event.key - 1] !== undefined) {
    // As they stand on the board, from the left.
    flip(order[event.key - 1]);
  }
}

$('play').onclick = press;
$('save').onclick = saveSound;
$('after').onclick = () => echoGoes(false);
$('before').onclick = () => echoGoes(true);
$('undo').onclick = undo;
$('again').onclick = startOver;
for (const button of $('sounds').children) button.onclick = () => takeDemo(+button.dataset.sound);
$('volume').value = store.get('volume') ?? 80;
bindSlider($('volume'), $('volumeText'), {
  unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); },
});
$('open').onclick = () => $('chooser').click();
$('chooser').onchange = () => {
  openFile($('chooser').files[0]);
  $('chooser').value = '';
};
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
// Files can be dragged onto the page. The shared part shows #drop meanwhile, and lets words and links be.
dropFiles(([file]) => openFile(file));

$('place').append(...Array.from({ length: 16 }, () => document.createElement('i')));
recall();
showAll();
takeDemo(2);
say('Press Play, and drag a pedal to another place.');
