// ───────────────────────── the music ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here to compose and to move everything on
// the map. So composing never keeps the audio thread waiting.
const { instance: { exports: game } } = await WebAssembly.instantiate(wasm);

contextRate = 48000; // what the music is composed at

const NAMES = ['camp', 'forest', 'ravine', 'keep'];
const Name = (site) => NAMES[site][0].toUpperCase() + NAMES[site].slice(1);
// Let the page draw. A hidden page draws nothing, and its timers can take a second each.
const breathe = () => (document.hidden ? undefined : new Promise((done) => setTimeout(done)));

// Every sound of the song, each as one or two channels. The page draws in between.
async function compose() {
  const sounds = [];
  game.compose(0);
  for (let count = game.sounds(), at = 0; at < count; at++) {
    $('status').textContent = `Composing the music, ${Math.round((100 * at) / count)} %`;
    await breathe();
    const frames = game.compose(at);
    sounds.push(Array.from({ length: game.made_channels() }, (_, side) => new Float32Array(game.memory.buffer, game.made(side), frames).slice()));
  }
  $('status').textContent = '';
  return sounds;
}

let composed = compose(); // a promise of the sounds. They are given away to the audio thread, and then it is empty

// Give the audio thread its music, in pieces.
async function hand({ node }) {
  const sounds = await (composed ??= compose());
  composed = undefined;
  const piece = game.piece_frames();
  const post = (message) => node.port.postMessage(message, message.piece?.map((side) => side.buffer) ?? []);
  for (const sides of sounds) {
    const frames = sides[0].length;
    post({ expect: { channels: sides.length, frames } });
    for (let from = 0; from < frames; from += piece) post({ piece: sides.map((side) => side.slice(from, from + piece)) });
    post({ complete: true });
  }
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for. The engine starts empty and gets its music when it is composed.
const first = () => [];
const level = () => ($('volume').value / 100) ** 2;

let wants = false; // whether a person wants to hear it. It can still be on its way
let given; // the sound that has its music
let handing = false; // whether it is on its way there
let asked = { place: -1, danger: -1 }; // what the engine was told last
let heard; // what is heard: { step, bridge, since, next, leaves }

async function press() {
  wants = !wants;
  if (live && given === live) return toggle();
  $('now').textContent = wants ? 'One moment' : 'Press Play, then tap a place';
  if (!wants || handing) return;
  handing = true;
  try {
    const running = await open(); // still inside the press, which is when a browser allows sound
    await hand(running);
    if (live === running) given = running;
  } catch {
    wants = false; // The shared part has said why.
  }
  handing = false;
  asked = { place: -1, danger: -1 };
  ask();
  if (wants && given) toggle();
}

// Tell the engine what the map says: whose music, and how near the wolf is.
function ask() {
  if (!live || given !== live) return;
  const place = game.pass(0);
  if (place !== asked.place) {
    asked.place = place;
    live.node.port.postMessage({ go: place });
  }
  const danger = game.nearness();
  // A step nobody can hear is not worth a message.
  if (Math.abs(danger - asked.danger) > 0.01 || (danger === 0) !== (asked.danger === 0)) {
    asked.danger = danger;
    live.node.port.postMessage({ danger });
  }
}

// The shared part calls this when a report of the engine is heard.
function light(step, message) {
  heard = step < 0 ? undefined : { ...message, step };
  if (!message) {
    // The browser took the sound away. It has the only copy of the music, so it is composed
    // again, and the next press begins from the beginning.
    wants = false;
    given = undefined;
    composed ??= compose();
  }
  showNow();
}

// The frame that is heard now.
const frameNow = () => (Math.min(...readings) + performance.now() / 1000) * live.context.sampleRate;

// The beat that is heard, counted from the beginning of what plays, and what is left to the change in beats.
function beats() {
  if (!heard || !live || !readings.length) return undefined;
  const now = frameNow();
  // A bridge is played in the tempo of the place it leads to, so this is right for both.
  const long = (60 / game.pulse(heard.step, 0)) * live.context.sampleRate;
  return { count: Math.max(0, (now - heard.since) / long), left: heard.next < 0 ? undefined : Math.max(0, (heard.leaves - now) / long) };
}

function showNow() {
  if (!heard) {
    if (!given) return;
    $('now').textContent = 'Paused';
    $('next').textContent = '';
    return;
  }
  const { count, left } = beats() ?? { count: 0 };
  const bar = Math.floor(count / game.pulse(heard.step, 1)) + 1;
  const now = heard.bridge ? `The bridge to the ${NAMES[heard.step]}` : `${Name(heard.step)}, bar ${bar}`;
  const next = left === undefined || heard.bridge ? '' : `On to the ${NAMES[heard.next]} in ${Math.ceil(left)} ${Math.ceil(left) === 1 ? 'beat' : 'beats'}`;
  if ($('now').textContent !== now) $('now').textContent = now;
  if ($('next').textContent !== next) $('next').textContent = next;
}

// ───────────────────────── the map ─────────────────────────

const SIZE = [100, 75];
const canvas = $('canvas');
const at = (number) => [game.spot(number), game.spot(number + 1)];
const SITES = NAMES.map((_, n) => ({ x: game.spot(6 + 3 * n), y: game.spot(7 + 3 * n), r: game.spot(8 + 3 * n) }));
const GLOW = ['#f0b35a', '#7fc48a', '#a9b4d8', '#e0745c'];

SITES.forEach(({ x, y, r }, n) => {
  $(`site${n}`).style.left = `${(100 * x) / SIZE[0]}%`;
  $(`site${n}`).style.top = `${(100 * (y + r * 0.72)) / SIZE[1]}%`;
  $(`site${n}`).onclick = () => walkTo(x, y);
});

// Numbers that are the same every time, so that every tree stays where it is.
function dice(seed) {
  let state = seed;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return (state >>> 8) / 2 ** 24;
  };
}

function shape(context, colour, points) {
  context.fillStyle = colour;
  context.beginPath();
  points.forEach(([x, y]) => context.lineTo(x, y));
  context.closePath();
  context.fill();
}

// What does not move, painted once for each size of the canvas.
function paintLand(width, height, scale) {
  const land = new OffscreenCanvas(width, height);
  const context = land.getContext('2d');
  context.scale(scale, scale);
  context.fillStyle = '#16231f';
  context.fillRect(0, 0, ...SIZE);
  const roll = dice(7);
  // Hills, drawn as lines of equal height around a few summits.
  context.strokeStyle = '#ffffff0b';
  context.lineWidth = 0.25;
  for (const [x, y, most] of [[50, 8, 26], [52, 68, 24], [4, 38, 20], [98, 38, 20]]) {
    for (let r = 3; r < most; r += 3.2) {
      context.beginPath();
      for (let turn = 0; turn <= 40; turn++) {
        const angle = (turn / 40) * 2 * Math.PI;
        const far = r * (1 + 0.16 * Math.sin(3 * angle + x) + 0.09 * Math.sin(5 * angle + r / 6));
        context.lineTo(x + 1.5 * far * Math.cos(angle), y + far * Math.sin(angle));
      }
      context.stroke();
    }
  }
  // The paths between the places pass the wolf's lair.
  context.strokeStyle = '#c9b79a2e';
  context.lineWidth = 1.1;
  context.setLineDash([1.6, 1.4]);
  for (const [a, b] of [[0, 1], [1, 2], [2, 3], [3, 0], [0, 2], [1, 3]]) {
    const [from, to] = [SITES[a], SITES[b]];
    context.beginPath();
    context.moveTo(from.x, from.y);
    context.quadraticCurveTo((from.x + to.x) / 2 + (from.y - to.y) * 0.08, (from.y + to.y) / 2 + (to.x - from.x) * 0.05, to.x, to.y);
    context.stroke();
  }
  context.setLineDash([]);
  SITES.forEach(({ x, y, r }, n) => {
    const ground = context.createRadialGradient(x, y, 0, x, y, r);
    ground.addColorStop(0, `${['#4a3a20', '#1f4630', '#3a4058', '#4d2a24'][n]}`);
    ground.addColorStop(0.75, `${['#2f2a1c', '#1a3427', '#272d3c', '#33211e'][n]}`);
    ground.addColorStop(1, '#16231f00');
    context.fillStyle = ground;
    context.beginPath();
    context.arc(x, y, r, 0, 7);
    context.fill();
  });
  // The camp: two tents and a fire.
  const [camp, forest, ravine, keep] = SITES;
  for (const [x, y, s] of [[camp.x - 5, camp.y - 1, 4.6], [camp.x + 5.4, camp.y - 3, 3.8]]) {
    shape(context, '#b98a4c', [[x - s, y + s * 0.8], [x, y - s * 0.7], [x + s, y + s * 0.8]]);
    shape(context, '#2a2013', [[x - s * 0.25, y + s * 0.8], [x, y - s * 0.1], [x + s * 0.25, y + s * 0.8]]);
  }
  // The forest: many trees, the lower ones in front.
  const trees = Array.from({ length: 54 }, () => {
    const [angle, far] = [roll() * 2 * Math.PI, Math.sqrt(roll()) * forest.r * 0.86];
    return [forest.x + far * Math.cos(angle), forest.y + far * Math.sin(angle) * 0.85, 1.5 + roll() * 1.3, roll()];
  }).sort((a, b) => a[1] - b[1]);
  for (const [x, y, s, shade] of trees) {
    const green = ['#2f6b46', '#3a7d50', '#27593c'][Math.floor(shade * 3)];
    shape(context, '#10201a', [[x - s, y + s * 1.2], [x, y - s * 1.6], [x + s, y + s * 1.2]]);
    shape(context, green, [[x - s * 0.9, y + s], [x, y - s * 1.5], [x + s * 0.2, y + s]]);
  }
  // The ravine: a crack in the ground with sharp edges.
  const edge = (side) => Array.from({ length: 9 }, (_, n) => [ravine.x - 11 + n * 2.75, ravine.y + side * (1.4 + 1.6 * roll()) + 3 * Math.sin(n * 0.9)]);
  const [upper, lower] = [edge(-1), edge(1)];
  shape(context, '#8b96b8', [...upper.map(([x, y]) => [x, y - 1]), ...upper.toReversed()]);
  shape(context, '#0b0f17', [...upper, ...lower.toReversed()]);
  for (let n = 0; n < 9; n++) {
    const [x, y, s] = [ravine.x - 10 + roll() * 20, ravine.y + (roll() < 0.5 ? -8 : 7) + roll() * 2, 0.7 + roll() * 1.2];
    shape(context, '#6d7694', [[x - s, y + s * 0.6], [x - s * 0.2, y - s], [x + s, y + s * 0.6]]);
  }
  // The keep: a wall, two towers and a gate.
  const [kx, ky] = [keep.x, keep.y];
  const block = (x, y, w, h, colour) => { context.fillStyle = colour; context.fillRect(kx + x, ky + y, w, h); };
  block(-7, -3, 14, 7, '#8d5648');
  for (const x of [-8.5, 4.5]) {
    block(x, -8, 4, 12, '#a86a58');
    for (const tooth of [0, 1.5, 3]) block(x + tooth, -9.2, 1, 1.4, '#a86a58');
  }
  for (const tooth of [-4, -2, 0, 2]) block(tooth, -4, 1, 1.2, '#8d5648');
  block(-1.7, -0.5, 3.4, 4.5, '#1b0d0a');
  return land;
}

function glow(context, x, y, r, colour) {
  const light = context.createRadialGradient(x, y, 0, x, y, r);
  light.addColorStop(0, colour);
  light.addColorStop(1, `${colour.slice(0, 7)}00`);
  context.fillStyle = light;
  context.beginPath();
  context.arc(x, y, r, 0, 7);
  context.fill();
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');
let land;
let awake = false;

function paint() {
  const ratio = devicePixelRatio || 1;
  const [width, height] = [canvas.clientWidth * ratio, canvas.clientHeight * ratio].map(Math.round);
  if (!width) return;
  const scale = width / SIZE[0];
  if (land?.width !== width || land?.height !== height) {
    [canvas.width, canvas.height] = [width, height];
    land = paintLand(width, height, scale);
  }
  const context = canvas.getContext('2d');
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.drawImage(land, 0, 0);
  context.scale(scale, scale);

  const beat = beats();
  // 1 on the beat, and gone before the next one.
  const hit = beat && !calm.matches ? (1 - (beat.count % 1)) ** 2 : 0.4;
  const time = calm.matches ? 0 : performance.now() / 1000;
  glow(context, SITES[0].x, SITES[0].y + 4, 5 + 0.5 * Math.sin(9 * time) + 0.4 * Math.sin(23 * time), '#ff9b3bcc');
  if (heard) {
    // A ring that beats in the tempo of the place that is heard. On the bridge it opens from the middle.
    const { x, y, r } = SITES[heard.step];
    const open = heard.bridge && beat ? Math.min(1, beat.count / game.pulse(heard.step, 1)) : 1;
    context.strokeStyle = GLOW[heard.step];
    context.globalAlpha = 0.35 + 0.65 * hit;
    context.lineWidth = 0.35 + 0.7 * hit;
    context.beginPath();
    context.arc(x, y, Math.max(0.1, r * open), 0, 7);
    context.stroke();
    if (heard.next >= 0 && !heard.bridge && beat) {
      // The place that comes next: its ring closes as the bar runs out.
      const next = SITES[heard.next];
      const left = Math.min(1, beat.left / game.pulse(heard.step, 1));
      context.strokeStyle = GLOW[heard.next];
      context.globalAlpha = 0.9;
      context.lineWidth = 0.6;
      context.beginPath();
      context.arc(next.x, next.y, next.r, -Math.PI / 2, -Math.PI / 2 + 2 * Math.PI * (1 - left));
      context.stroke();
    }
    context.globalAlpha = 1;
  }

  const [walker, goal, wolf] = [at(0), at(2), at(4)];
  if (Math.hypot(goal[0] - walker[0], goal[1] - walker[1]) > 0.5) {
    context.strokeStyle = '#fff6';
    context.lineWidth = 0.35;
    context.setLineDash([0.8, 1.2]);
    context.beginPath();
    context.moveTo(...walker);
    context.lineTo(...goal);
    context.stroke();
    context.setLineDash([]);
    context.beginPath();
    context.arc(...goal, 1.1, 0, 7);
    context.stroke();
  }

  const danger = game.nearness();
  // The wolf: asleep it is a dark heap. Awake it has eyes.
  const [wx, wy] = wolf;
  const side = walker[0] < wx ? -1 : 1;
  const wolfAt = (points) => points.map(([x, y]) => [wx + side * x, wy + y]);
  if (awake || Math.hypot(wx - 50, wy - 40) > 0.1) {
    if (danger > 0) glow(context, wx, wy, 5 + 5 * danger, '#d8322a99');
    shape(context, '#0a0c0d', wolfAt([[-4, -0.6], [-2.6, -1.6], [1, -1.6], [1.7, -3.6], [2.4, -2.6], [4.4, -1.4], [2.6, -0.5], [2.2, 2.4], [1.4, 2.4], [1, 0.5], [-1.8, 0.5], [-2, 2.4], [-2.8, 2.4], [-3, 0]]));
    context.fillStyle = '#ffd34d';
    context.fillRect(wx + side * 2.5 - 0.3, wy - 2, 0.6, 0.45);
  } else shape(context, '#0a0c0d', wolfAt([[-3.4, 1.3], [-2.4, -0.4], [0, -1.1], [2, -0.5], [3.4, 1.3]]));

  // The walker with a lantern.
  const [x, y] = walker;
  glow(context, x, y, 7, '#ffe2a066');
  context.fillStyle = '#10100e';
  context.beginPath();
  context.arc(x, y - 1.9, 1.35, 0, 7);
  context.fill();
  shape(context, '#10100e', [[x - 1.9, y + 2.6], [x - 0.9, y - 1.2], [x + 0.9, y - 1.2], [x + 1.9, y + 2.6]]);
  shape(context, '#e8e0cf', [[x - 1.4, y + 2.1], [x - 0.6, y - 0.9], [x + 0.6, y - 0.9], [x + 1.4, y + 2.1]]);
  context.fillStyle = '#e8c9a0';
  context.beginPath();
  context.arc(x, y - 1.9, 0.95, 0, 7);
  context.fill();

  if (danger > 0) {
    const night = context.createRadialGradient(50, 37, 25, 50, 37, 66);
    night.addColorStop(0, '#7a0f0a00');
    night.addColorStop(1, '#7a0f0a');
    context.globalAlpha = danger * (0.55 + 0.25 * hit);
    context.fillStyle = night;
    context.fillRect(0, 0, ...SIZE);
    context.globalAlpha = 1;
  }
}

function walkTo(x, y) {
  game.walk_to(x, y);
}

// ───────────────────────── every picture ─────────────────────────

const held = new Set(); // the arrow keys that are down
const STEP = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
let last = performance.now();

requestAnimationFrame(function draw() {
  const now = performance.now();
  // A page in the background gets no pictures. When it comes back, nobody has walked far.
  const seconds = Math.min(0.1, (now - last) / 1000);
  last = now;
  if (held.size) {
    const [x, y] = at(0);
    const [right, down] = [...held].reduce(([a, b], key) => [a + STEP[key][0], b + STEP[key][1]], [0, 0]);
    walkTo(x + 6 * right, y + 6 * down);
  }
  game.pass(seconds);
  ask();
  paint();
  showNow();
  requestAnimationFrame(draw);
});

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Pause' : 'Play';
  showNow();
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 9000);
}

// ───────────────────────── hands ─────────────────────────

function point(event) {
  const box = canvas.getBoundingClientRect();
  walkTo(((event.clientX - box.left) / box.width) * SIZE[0], ((event.clientY - box.top) / box.height) * SIZE[1]);
}

let leading = false;
canvas.onpointerdown = (event) => {
  if (event.button) return;
  leading = true;
  canvas.setPointerCapture(event.pointerId);
  point(event);
};
canvas.onpointermove = (event) => { if (leading) point(event); };
canvas.onpointerup = canvas.onpointercancel = () => { leading = false; };

function wake() {
  awake = !awake;
  game.wake(awake);
  $('wolf').ariaPressed = awake;
  $('wolf').textContent = awake ? 'Call the wolf off' : 'Wake the wolf';
}

function typed(event) {
  const slider = event.target.matches?.('input') && event.key !== ' ';
  if (event.ctrlKey || event.metaKey || event.altKey || slider) return;
  const down = event.type === 'keydown';
  const { key } = event;
  if (Object.hasOwn(STEP, key)) held[down ? 'add' : 'delete'](key);
  else if (key === ' ') { if (down && !event.repeat) press(); }
  else if (key.toLowerCase() === 'w') { if (down && !event.repeat) wake(); }
  else if (SITES[key - 1]) { if (down) walkTo(SITES[key - 1].x, SITES[key - 1].y); }
  else return;
  // Everywhere on the page, so Space must not press the button that has the focus as well. Enter still does.
  event.preventDefault();
}
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
addEventListener('blur', () => held.clear());

const store = {
  get(key) { try { return localStorage.getItem(`adaptive-soundtrack.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`adaptive-soundtrack.${key}`, value); } catch { /* a private window */ } },
};

$('play').onclick = press;
$('wolf').onclick = wake;
$('volume').value = store.get('volume') ?? 80;
bindSlider($('volume'), $('volumeText'), {
  unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); },
});
