// ───────────────────────── the patch ─────────────────────────

// The engine's module is used twice: by the browser's audio thread for the sound, and here, where it holds the patch and says what
// is refused. Both are told of a change in the same words, those of the terminal: 'osc1 > filter1', 'osc1 pitch=220', 'add echo'.
const desk = (await WebAssembly.instantiate(wasm)).instance.exports;

const words = (of) => {
  const length = desk[of]();
  return new TextDecoder().decode(new Uint8Array(desk.memory.buffer, desk.text(), length));
};
function ask(what, said) {
  const bytes = new TextEncoder().encode(said);
  const room = desk.text_room(bytes.length);
  if (room) new Uint8Array(desk.memory.buffer, room, bytes.length).set(bytes);
  return Boolean(room && desk[what]());
}
const KINDS = JSON.parse(words('kinds')); // { osc: [{ id, unit, min, max, start, factors, choices }, ...], ... }
const kindOf = (name) => name.replace(/\d+$/, '');
const patchText = () => words('patch');
const DEMO = patchText();

// The patch as the page draws it: { modules: Map of name to [value, ...], cables: [[from, to], ...] }.
function read() {
  const modules = new Map();
  const cables = [];
  for (const line of patchText().trim().split('\n')) {
    const [name, ...rest] = line.split(' ');
    if (rest[0] === '>') cables.push([name, rest[1]]);
    else modules.set(name, KINDS[kindOf(name)].map(({ choices }, n) => { const value = rest[n].split('=')[1]; return choices.length ? choices.indexOf(value) : Number(value); }));
  }
  return { modules, cables };
}
let patch = read();
const joined = (from, to) => patch.cables.some(([a, b]) => a === from && b === to);

const store = {
  get() { try { return localStorage.getItem('patch-bay.patch'); } catch { return null; } },
  set(value) { try { localStorage.setItem('patch-bay.patch', value); } catch { /* a private window */ } },
};

// ───────── changes, and Undo ─────────

let past = []; // { text, name }: the patch before each step, and what the step was
let future = [];
let before = DEMO; // the patch as the last step left it

function step(name) {
  const now = patchText();
  if (now === before) return;
  past.push({ text: before, name });
  if (past.length > 200) past.shift();
  future = [];
  before = now;
  store.set(now);
  showSteps();
}

// Do what the lines say, all of them or none, as one step.
function change(name, ...lines) {
  const was = patchText();
  for (const line of lines) {
    if (ask('tell', line)) continue;
    say(sentence(words('refusal')));
    ask('take_over', was);
    return false;
  }
  sendTurned(); // a knob's last way comes before what may take its module away
  if (live) for (const line of lines) live.node.port.postMessage({ line });
  step(name);
  show();
  return true;
}
// All of another patch. With a name it is a step, and without one it is Undo's own.
function takeOver(text, name) {
  turned.clear();
  if (!ask('take_over', text)) {
    say(sentence(words('refusal')));
    return;
  }
  if (live) live.node.port.postMessage({ patch: text });
  if (name) step(name);
  before = text;
  store.set(text);
  show();
}
function history(from, to, done) {
  const last = from.pop();
  if (!last) return;
  to.push({ text: patchText(), name: last.name });
  unhold();
  takeOver(last.text);
  say(`${last.name}: ${done}.`);
  showSteps();
}
// The engine's words as a sentence, with the modules called what they are called here.
const sentence = (why) => {
  const said = why.replace(/\b(osc|filter|echo)\d+\b/g, titleOf);
  return `${said[0].toUpperCase()}${said.slice(1)}${said.endsWith('.') ? '' : '.'}`;
};

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The volume is the knob of `out`, so this is only on or off.
const first = () => [{ patch: patchText() }];
const level = () => (playing ? 1 : 0);

let bar; // the frame that the bar which is heard began on
let resting;
// Silent, it need not be worked out. The bay goes on from there with the next Play.
function rest() {
  clearTimeout(resting);
  const was = live;
  if (!playing && was) resting = setTimeout(() => was.context.suspend(), 200);
}
// The shared part wakes the sound at each of these, whether it plays or not.
for (const kind of ['click', 'visibilitychange']) document.addEventListener(kind, rest);

async function press() {
  setPlaying(!playing);
  clearTimeout(resting);
  if (!playing) {
    setLevel();
    lamps();
    rest();
    return;
  }
  let running;
  try { running = await open(); } catch { return; } // the shared part has said why
  if (!playing) { // Stop was pressed while the sound was starting
    setLevel();
    rest();
    return;
  }
  if (running.context.state !== 'running') running.context.resume();
  if (!running.ear) {
    running.ear = new AnalyserNode(running.context, { fftSize: 1024 });
    running.volume.connect(running.ear);
  }
  setLevel();
  requestAnimationFrame(follow);
  requestAnimationFrame(animate);
}

// The shared part calls this when a beat of the bar is heard: 0 to 3.
function light(beat, report) {
  bar = report && beat >= 0 ? report.frame - beat * live.context.sampleRate / 2 : undefined;
}

const BAR = 2; // seconds
const heardWave = new Float32Array(1024);
function animate() {
  if (!playing) return;
  lamps();
  if (live?.ear) {
    live.ear.getFloatTimeDomainData(heardWave);
    // From where it goes up through zero, so that a steady tone stands still.
    const at = Math.max(0, heardWave.findIndex((x, n) => n < 512 && x <= 0 && heardWave[n + 1] > 0));
    wave?.show(heardWave.subarray(at, at + 512));
  }
  requestAnimationFrame(animate);
}
// The lamp of an oscillator flashes with each of its hits.
function lamps() {
  const heard = playing && live && bar !== undefined ? (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate - bar : undefined;
  for (const [name, { lamp }] of cards) {
    if (!lamp) continue;
    const beat = patch.modules.get(name)[3];
    const since = heard >= 0 && beat ? (heard / live.context.sampleRate) % (BAR / beat) : Infinity;
    lamp.style.opacity = heard === undefined ? '' : beat ? 0.12 + 0.88 * Math.max(0, 1 - 6 * since) : 0.7;
  }
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

// ───────────────────────── a file ─────────────────────────

// The first four bars of the patch as it is now. They are made here and not on the audio thread, so the sound goes on meanwhile.
async function wavFile(bits) {
  if (!desk.save(context?.sampleRate ?? 48000, bits)) throw new Error(words('refusal'));
  return wavInPieces(desk);
}

let making = false;
async function saveSound() {
  if (making) return;
  making = true;
  const name = 'patch-bay-4-bars.wav';
  say('Making the file');
  try {
    saveFile(await wavFile(24), name);
    say(`Saved ${name}`);
  } catch (error) {
    say(`Not saved: ${error.message}.`);
  } finally {
    making = false;
  }
}

// ───────────────────────── the modules ─────────────────────────

const HUES = { osc: 24, filter: 262, echo: 160, out: 205 };
const LABELS = { osc: 'Oscillator', filter: 'Filter', echo: 'Echo' };
const titleOf = (name) => (name === 'out' ? 'Out' : name.replace(/^(\D+)(\d+)$/, (_, kind, number) => `${LABELS[kind]} ${number}`));
// Each oscillator's own colour, so that a cable shows where it comes from.
const hueOf = (name) => HUES[kindOf(name)] + (Number(name.match(/\d+$/)?.[0] ?? 1) - 1) * 22;

const three = (value) => Number(value.toPrecision(3));
const FORMATS = {
  Hz: (value) => (value >= 1000 ? `${three(value / 1000)}k` : String(three(value))),
  beat: (value) => (value ? String(value) : 'steady'),
  pan: (value) => (Math.abs(value) < 0.005 ? 'middle' : `${Math.round(100 * Math.abs(value))} ${value < 0 ? 'left' : 'right'}`),
  time: (value) => String(Math.round(1000 * value)),
  resonance: (value) => String(three(value)),
  share: (value) => String(Math.round(100 * value)),
};
const formatOf = ({ id, unit }) => FORMATS[unit] ?? FORMATS[id] ?? FORMATS.share;
const unitOf = ({ id, unit }) => (id === 'time' ? 'ms' : unit === 'Hz' ? 'Hz' : ['level', 'feedback', 'mix'].includes(id) ? '%' : '');

const cards = new Map(); // name: { card, lamp, controls }
let wave;

const fromTemplate = (id) => document.importNode($(id).content, true).firstElementChild;

function makeCard(name) {
  const kind = kindOf(name);
  const card = fromTemplate('module');
  const title = titleOf(name);
  card.dataset.name = name;
  card.style.setProperty('--hue', hueOf(name));
  card.ariaLabel = title;
  card.querySelector('h2').textContent = title;
  if (kind !== 'osc') card.querySelector('.lamp').remove();
  const away = card.querySelector('.away');
  if (kind === 'out') away.remove();
  else {
    away.ariaLabel = `Remove ${title}`;
    away.onclick = () => {
      if (change(`Remove ${title}`, `remove ${name}`)) say(`${title} is gone, with its cables.`);
      $(kind).querySelector('.add').focus({ preventScroll: true });
    };
  }
  for (const side of ['in', 'out']) {
    const socket = card.querySelector(`.${side}`);
    if (kind === (side === 'in' ? 'osc' : 'out')) socket.remove();
    else bindSocket(socket, name, side);
  }
  const controls = KINDS[kind].map((rule, n) => {
    const set = (value) => turn(name, rule.id, value);
    const label = rule.id;
    if (rule.choices.length) {
      const choice = fromTemplate('choice');
      const list = choice.querySelector('select');
      choice.querySelector('span').textContent = label;
      list.append(...rule.choices.map((one) => new Option(one, one)));
      list.ariaLabel = `${title}, ${label}`;
      list.onchange = () => { set(list.value); step(`${title}, ${label}`); };
      card.querySelector('.knobs').prepend(choice);
      return { show: (value) => { list.value = rule.choices[value]; } };
    }
    const one = fromTemplate('knob');
    const [input, , output] = one.children;
    Object.assign(input, { min: rule.min, max: rule.max, step: rule.id === 'beat' ? 1 : 'any', value: patch.modules.get(name)[n] });
    input.ariaLabel = `${title}, ${label}`;
    one.children[1].textContent = label;
    card.querySelector('.knobs').append(one);
    return Glyphwork.bindKnob(input, output, {
      unit: unitOf(rule), home: rule.start, format: formatOf(rule), scale: scaleOf(rule), onInput: set, onEnd: () => step(`${title}, ${label}`),
    });
  });
  if (kind === 'out') {
    const canvas = document.createElement('canvas');
    canvas.className = 'wave';
    canvas.role = 'img';
    canvas.ariaLabel = 'The wave that goes to the loudspeakers';
    card.append(canvas);
    wave = Glyphwork.bindLine(canvas, { low: -1, high: 1, zero: 0 });
  }
  return { card, lamp: card.querySelector('.lamp'), controls };
}
// Equal ways on the knob are equal factors, as for a frequency. Three digits are enough for all of them.
function scaleOf({ id, min, max, factors }) {
  if (id === 'beat') return undefined;
  const within = (value) => Math.min(max, Math.max(min, three(value)));
  return factors
    ? { place: (value) => Math.log(value / min) / Math.log(max / min), value: (place) => within(min * (max / min) ** place) }
    : { place: (value) => (value - min) / (max - min), value: (place) => within(min + place * (max - min)) };
}

// A knob is heard on its way, at most once for each picture. When the hand lets go, all of it is one step.
const turned = new Map();
function turn(name, id, value) {
  ask('tell', `${name} ${id}=${value}`);
  patch = read();
  if (!live) return;
  if (!turned.size) {
    requestAnimationFrame(sendTurned);
    if (document.hidden) sendTurned();
  }
  turned.set(`${name} ${id}`, value);
}
function sendTurned() {
  for (const [knob, value] of turned) live?.node.port.postMessage({ line: `${knob}=${value}` });
  turned.clear();
}

function show() {
  patch = read();
  for (const [name, { card }] of cards) {
    if (!patch.modules.has(name)) { card.remove(); cards.delete(name); }
  }
  for (const [name, values] of patch.modules) {
    if (!cards.has(name)) cards.set(name, makeCard(name));
    cards.get(name).controls.forEach((control, n) => control.show(values[n]));
  }
  // By number, each kind in its own column. What stands right is not touched, or it would lose the focus.
  for (const kind of Object.keys(KINDS)) {
    const column = $(kind === 'out' ? 'last' : kind);
    const wanted = [...cards.keys()].filter((name) => kindOf(name) === kind).sort((a, b) => a.localeCompare(b, 'en', { numeric: true }));
    wanted.forEach((name, n) => { const { card } = cards.get(name); if (column.children[n] !== card) column.insertBefore(card, column.children[n] ?? null); });
  }
  for (const [name, { card }] of cards) {
    const ends = (side, other) => patch.cables.filter((cable) => cable[side] === name).map((cable) => titleOf(cable[other])).join(', ');
    const [into, from] = [ends(1, 0), ends(0, 1)];
    const [input, output] = ['.in', '.out'].map((side) => card.querySelector(`.socket${side}`));
    if (input) input.ariaLabel = `${titleOf(name)}, input${into && `, from ${into}`}`;
    if (output) output.ariaLabel = `${titleOf(name)}, output${from && `, to ${from}`}`;
  }
  drawCables();
}

function showSteps() {
  for (const [id, steps] of [['undo', past], ['redo', future]]) {
    $(id).disabled = !steps.length;
    $(id).title = steps.at(-1)?.name ?? '';
  }
  $('again').disabled = before === DEMO;
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── the cables ─────────────────────────

const svg = (tag, more) => {
  const one = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [name, value] of Object.entries(more)) one.setAttribute(name, value);
  return one;
};
const upright = matchMedia('(max-width: 800px)'); // then the sound goes down, and not to the right
const socketOf = (name, side) => cards.get(name)?.card.querySelector(`.socket.${side}`);
function placeOf(socket) {
  const [own, all] = [socket, $('bay')].map((one) => one.getBoundingClientRect());
  return [own.x + own.width / 2 - all.x, own.y + own.height / 2 - all.y];
}
// It leaves a socket in the way the sound goes, and hangs through a little.
function curve([x, y], [u, v]) {
  const bend = Math.max(34, 0.5 * Math.abs(upright.matches ? v - y : u - x));
  return upright.matches ? `M${x} ${y}C${x} ${y + bend} ${u} ${v - bend} ${u} ${v}` : `M${x} ${y}C${x + bend} ${y + 10} ${u - bend} ${v + 10} ${u} ${v}`;
}
function drawCables() {
  const all = patch.cables.map(([from, to]) => {
    const group = svg('g', { style: `--hue: ${hueOf(from)}` });
    const d = curve(placeOf(socketOf(from, 'out')), placeOf(socketOf(to, 'in')));
    const lifted = held?.moved && held.old?.[0] === from && held.old[1] === to;
    group.append(svg('path', { d, class: `seen${lifted ? ' lifted' : ''}` }), svg('path', { d, class: 'hit' }));
    group.dataset.cable = `${from} > ${to}`;
    group.lastChild.onclick = () => pull(from, to);
    return group;
  });
  if (held?.moved) {
    const ends = [placeOf(socketOf(held.name, held.side)), held.at];
    if (held.side === 'in') ends.reverse();
    all.push(svg('path', { d: curve(...ends), class: 'held' }));
  }
  $('cables').replaceChildren(...all);
  // Once more in front of the modules, but faint: so one sees where a cable goes on, and the knobs under it can be turned.
  $('behind').replaceChildren(...all.map((one) => { const faint = one.cloneNode(true); faint.querySelector('.hit')?.remove(); return faint; }));
}

const join = (from, to) => { if (change(`${titleOf(from)} to ${titleOf(to)}`, `${from} > ${to}`)) say(`${titleOf(from)} goes to ${titleOf(to)}.`); };
const pull = (from, to) => { if (change(`Pull ${titleOf(from)} from ${titleOf(to)}`, `${from} x ${to}`)) say(`${titleOf(from)} no longer goes to ${titleOf(to)}.`); };

// ───────── a hand on a socket ─────────

// The end in the hand: { name, side } is the socket that stays. By pointer also `at`, `moved`, `pointer`, and `old`, the cable that
// was pulled out of an input to go somewhere else.
let held;
const otherSide = (side) => (side === 'out' ? 'in' : 'out');
const pair = (one, name) => (one.side === 'out' ? [one.name, name] : [name, one.name]);

// Whether the end in the hand could go into this module: '' if so, or why not.
function refusal(name) {
  if (!socketOf(name, otherSide(held.side))) return held.side === 'out' ? `${titleOf(name)} has no input.` : `${titleOf(name)} has no output.`;
  const [from, to] = pair(held, name);
  if (joined(from, to)) return `${titleOf(from)} goes to ${titleOf(to)} already.`;
  return ask('allows', `${from} > ${to}`) ? '' : sentence(words('refusal'));
}
function hold(what) {
  held = what;
  $('bay').classList.add('holding');
  for (const [name, { card }] of cards) {
    card.classList.toggle('from', name === held.name);
    card.classList.toggle('can', !refusal(name));
    for (const socket of card.querySelectorAll('.socket')) {
      socket.classList.toggle('fits', socket.classList.contains(otherSide(held.side)));
      socket.ariaPressed = name === held.name && socket.classList.contains(held.side);
    }
  }
}
function unhold() {
  if (!held) return;
  held = undefined;
  $('bay').classList.remove('holding');
  for (const { card } of cards.values()) {
    card.classList.remove('from', 'can', 'over');
    for (const socket of card.querySelectorAll('.socket')) socket.ariaPressed = false;
  }
  drawCables();
}

// Two presses: a socket, then the other. If the two are joined already, the second press pulls the cable out.
function choose(name, side) {
  if (!held) {
    hold({ name, side });
    say(`${titleOf(name)}, ${side === 'out' ? 'output' : 'input'}: now choose the other end.`);
  } else if (held.name === name && held.side === side) {
    unhold();
    say('');
  } else if (held.side === side) {
    hold({ name, side }); // another one instead
  } else {
    const [from, to] = pair(held, name);
    unhold();
    if (joined(from, to)) pull(from, to); else join(from, to);
  }
}

function bindSocket(socket, name, side) {
  socket.ariaPressed = false;
  let dragged = false;
  socket.onclick = () => { if (!dragged) choose(name, side); dragged = false; };
  socket.onpointerdown = (event) => {
    dragged = false;
    if (event.button || held?.pointer !== undefined) return;
    const { pointerId: pointer, clientX, clientY } = event;
    const way = new AbortController();
    const listen = { signal: way.signal };
    let over;
    const move = (now) => {
      if (now.pointerId !== pointer) return;
      if (!dragged) {
        if (Math.hypot(now.clientX - clientX, now.clientY - clientY) < 6) return;
        dragged = true;
        // Out of an input comes the cable that was put in last, and its other end stays where it is.
        const old = side === 'in' ? patch.cables.findLast(([, to]) => to === name) : undefined;
        unhold();
        hold({ ...(old ? { name: old[0], side: 'out', old } : { name, side }), pointer, moved: true });
      }
      const box = $('bay').getBoundingClientRect();
      held.at = [now.clientX - box.x, now.clientY - box.y];
      const next = document.elementFromPoint(now.clientX, now.clientY)?.closest('.module')?.dataset.name;
      if (next !== over) {
        over = next;
        for (const [one, { card }] of cards) card.classList.toggle('over', one === over && card.classList.contains('can'));
        const why = over && over !== held.name && over !== held.old?.[1] ? refusal(over) : '';
        say(why);
      }
      drawCables();
    };
    const end = (now) => {
      if (now.pointerId !== pointer) return;
      way.abort();
      if (!dragged) return;
      // A click may follow on the same socket. It is no press then.
      setTimeout(() => { dragged = false; });
      const { old } = held;
      const why = over && over !== held.name && over !== old?.[1] ? refusal(over) : undefined;
      const [from, to] = over ? pair(held, over) : [];
      unhold();
      if (now.type === 'pointercancel') return;
      if (why === '') {
        if (!old) join(from, to);
        else if (change(`Move the cable of ${titleOf(from)}`, `${old[0]} x ${old[1]}`, `${from} > ${to}`)) say(`${titleOf(from)} goes to ${titleOf(to)}, and no longer to ${titleOf(old[1])}.`);
      } else if (why) say(why);
      else if (old && !over) pull(...old);
    };
    document.addEventListener('pointermove', move, listen);
    for (const type of ['pointerup', 'pointercancel']) document.addEventListener(type, end, listen);
  };
}

// ───────────────────────── hands ─────────────────────────

$('play').onclick = press;
$('save').onclick = saveSound;
for (const kind of ['osc', 'filter', 'echo']) {
  $(kind).querySelector('.add').onclick = () => {
    const names = new Set(patch.modules.keys());
    if (!change(`Add ${LABELS[kind]}`, `add ${kind}`)) return;
    const name = [...patch.modules.keys()].find((one) => !names.has(one));
    say(`${titleOf(name)} is there. Join it to be heard.`);
    socketOf(name, 'out').focus();
  };
}
$('undo').onclick = () => history(past, future, 'taken back');
$('redo').onclick = () => history(future, past, 'done again');
$('again').onclick = () => {
  unhold();
  takeOver(DEMO, 'Start again');
};

document.addEventListener('keydown', (event) => {
  const { key, target } = event;
  if ((event.ctrlKey || event.metaKey) && !event.altKey && ['z', 'y'].includes(key.toLowerCase())) {
    event.preventDefault();
    $(key.toLowerCase() === 'y' || event.shiftKey ? 'redo' : 'undo').click();
  } else if (event.ctrlKey || event.metaKey || event.altKey) return;
  else if (key === ' ' && target.tagName !== 'SELECT' && target.tagName !== 'SUMMARY') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat) press();
  } else if (key === 'Escape' && held?.pointer === undefined) unhold();
});
// Space presses a button when it is let go.
document.addEventListener('keyup', (event) => { if (event.key === ' ' && event.target.tagName === 'BUTTON') event.preventDefault(); });

// The patch of the last visit, if it is one.
const kept = store.get();
if (kept && ask('take_over', kept)) before = patchText();
show();
showSteps();
showPlaying();
new ResizeObserver(drawCables).observe($('bay'));
document.fonts?.ready.then(drawCables);
