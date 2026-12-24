// ───────────────────────── the theory ─────────────────────────

// The engine's module is used twice: by the browser's audio thread to play, and here to ask it about a key. So there is
// one theory, in Rust, and this page only shows it.
const { instance: { exports: theory } } = await WebAssembly.instantiate(wasm);

function describe({ pitch, scale, sevenths }) {
  const length = theory.describe(pitch, scale, sevenths);
  return JSON.parse(new TextDecoder().decode(new Uint8Array(theory.memory.buffer, theory.text(), length)));
}

const SCALES = ['Major', 'Minor', 'Harmonic minor', 'Dorian', 'Mixolydian'];
// In the engine's order, with the beats that groups begin on.
const METERS = [
  { name: '4/4', beats: 4, groups: [0, 2] },
  { name: '3/4', beats: 3, groups: [0] },
  { name: '5/4', beats: 5, groups: [0, 3] },
  { name: '6/8', beats: 6, groups: [0, 3] },
  { name: '7/8', beats: 7, groups: [0, 2, 4] },
];
const FUNCTIONS = [
  { name: 'Home', hue: 165, says: 'It is at rest' },
  { name: 'Away', hue: 255, says: 'It moves away from home' },
  { name: 'Tension', hue: 60, says: 'It wants to go home' },
];
const MOST_BARS = 8;

// ───────────────────────── the song ─────────────────────────

// Bars as text: the chord's number and the meter's place in the list.
const barsOf = (text) => text.split(' ').map(([degree, meter]) => ({ degree: degree - 1, meter: +meter }));

const EXAMPLES = {
  Pop: { scale: 0, sevenths: false, tempo: 100, bars: barsOf('10 50 60 40') },
  Jazz: { scale: 0, sevenths: true, tempo: 132, bars: barsOf('20 50 10 60') },
  Ballad: { scale: 2, sevenths: false, tempo: 92, bars: barsOf('10 60 40 50') },
  Odd: { scale: 3, sevenths: false, tempo: 150, bars: barsOf('14 44 14 72') },
};

let song = { pitch: 0, chords: true, clicks: true, ...EXAMPLES.Pop };

const between = (x, low, high) => Math.min(high, Math.max(low, Math.round(x)));

// A song as text for the address and for storage: version, key, scale, notes in a chord, tempo, what plays, bars.
function write({ pitch, scale, sevenths, tempo, chords, clicks, bars }) {
  const digits = bars.map(({ degree, meter }) => `${degree + 1}${meter}`).join('');
  return ['1', pitch, scale, sevenths ? 4 : 3, tempo, (chords ? 1 : 0) + (clicks ? 2 : 0), digits].join('-');
}

// The other way. Null for anything that is not a song: an address is typed, cut off and edited by people.
function read(text) {
  const parts = /^1-(\d|1[01])-([0-4])-([34])-(\d{1,3})-([0-3])-((?:[1-7][0-4]){1,8})$/.exec(text ?? '');
  if (!parts) return null;
  const [pitch, scale, size, tempo, plays] = parts.slice(1, 6).map(Number);
  return {
    pitch, scale, sevenths: size === 4, tempo: between(tempo, 40, 240), chords: plays % 2 === 1, clicks: plays > 1,
    bars: barsOf(parts[6].match(/../g).join(' ')),
  };
}

// Storage throws when the browser has switched it off for this page.
const store = {
  get(key) { try { return localStorage.getItem(`music-theory.${key}`); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(`music-theory.${key}`, value); } catch { /* the address still has it */ } },
};

song = read(location.hash.slice(1)) ?? read(store.get('song')) ?? song;

let saving;
function save() {
  clearTimeout(saving);
  const text = write(song);
  store.set('song', text);
  // Browsers limit how often a page may change its address, and a slider changes the song sixty times a second.
  saving = setTimeout(() => history.replaceState(null, '', `#${text}`), 250);
}

// ───────────────────────── the page ─────────────────────────

let key = describe(song);
let on = -1; // the chord heard last, a degree from 0; -1 before the first
let from = -1; // the one before it
let chosen = -1; // the bar that the next chord goes into
let sounding = -1; // the bar that is heard while it plays

const UNDO = 200;
let before = []; // the song before each change, as text
let dragging = false; // the tempo is being moved: all of one move is one change

const cards = [];
const pianoKeys = new Map();

function make(tag, className, attributes = {}, ...children) {
  const element = document.createElement(tag);
  element.className = className;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
}

function choices(id, names, press) {
  names.forEach((name, n) => {
    const button = make('button', '', {}, name);
    button.onclick = () => press(n, name);
    $(id).append(button);
  });
}

function build() {
  choices('scales', SCALES, (scale) => change(() => { song.scale = scale; }));
  choices('keys', Array(12).fill(''), (pitch) => change(() => { song.pitch = pitch; }));
  choices('examples', Object.keys(EXAMPLES), (_, name) => {
    chosen = -1;
    // An example takes the place of the bars. Whoever made those is told where they went.
    const own = ![...$('examples').children].some((button) => button.ariaPressed === 'true');
    change(() => { song = { ...song, ...EXAMPLES[name], bars: EXAMPLES[name].bars.map((bar) => ({ ...bar })) }; });
    if (own) say('Undo brings back your own bars.');
  });

  for (let degree = 0; degree < 7; degree++) {
    const card = make('button', 'chord', {},
      make('span', 'roman'), make('span', 'symbol'), make('span', 'function'), make('span', 'notes'), make('span', 'tag'));
    // On the way down, not on release: an instrument answers at once.
    card.addEventListener('pointerdown', (event) => { if (event.button === 0) press(degree); });
    // Enter and screen readers press with no pointer.
    card.addEventListener('click', (event) => { if (event.detail === 0) press(degree); });
    card.addEventListener('pointerenter', (event) => { if (event.pointerType === 'mouse') preview(degree); });
    card.addEventListener('pointerleave', () => explain());
    cards.push(card);
    $('chords').append(card);
  }

  // G2 to A4. A black key stands on the line between two white ones.
  const white = (pitch) => [0, 2, 4, 5, 7, 9, 11].includes(pitch % 12);
  const whites = Array.from({ length: 27 }, (_, i) => 43 + i).filter(white).length;
  let left = 0;
  const strip = make('div', 'strip');
  for (let number = 43; number <= 69; number++) {
    const button = make('button', white(number) ? 'white' : 'black', { tabindex: -1 }, make('span', ''));
    if (!white(number)) button.style.left = `${(100 * left) / whites}%`;
    else left += 1;
    button.addEventListener('pointerdown', (event) => { if (event.button === 0) strike(number); });
    button.addEventListener('click', (event) => { if (event.detail === 0) strike(number); });
    pianoKeys.set(number, button);
    strip.append(button);
  }
  $('piano').append(strip);
}

function show() {
  key = describe(song);
  [...$('scales').children].forEach((button, scale) => { button.ariaPressed = scale === song.scale; });
  [...$('keys').children].forEach((button, pitch) => {
    // A key's name depends on the scale: the same piano key is D♭ in one and C♯ in another.
    button.textContent = describe({ ...song, pitch }).scale[0];
    button.ariaPressed = pitch === song.pitch;
  });
  // On a phone the keys and the scales are rows that move sideways.
  for (const row of [$('keys'), $('scales')]) {
    const { offsetLeft, offsetWidth } = row.querySelector('[aria-pressed=true]');
    row.scrollLeft = offsetLeft - row.offsetLeft - (row.clientWidth - offsetWidth) / 2;
  }
  for (const button of $('examples').children) {
    const { pitch, chords, clicks } = song;
    button.ariaPressed = write({ ...EXAMPLES[button.textContent], pitch, chords, clicks }) === write(song);
  }
  key.chords.forEach((chord, degree) => {
    const card = cards[degree];
    const { name, hue } = FUNCTIONS[chord.function];
    card.style.setProperty('--hue', hue);
    card.classList.toggle('long', chord.symbol.length > 6);
    const [roman, symbol, job, notes] = card.children;
    roman.textContent = chord.roman;
    symbol.textContent = chord.symbol;
    job.textContent = name;
    notes.textContent = chord.notes.join(' ');
  });
  for (const [number, button] of pianoKeys) {
    const at = key.pitches.indexOf(number % 12);
    button.classList.toggle('inside', at >= 0);
    button.firstChild.textContent = at >= 0 ? key.scale[at] : '';
    button.setAttribute('aria-label', at >= 0 ? key.scale[at] : 'not in the scale');
  }
  $('sevenths').ariaPressed = song.sevenths;
  $('chordsOn').ariaPressed = song.chords;
  $('clicksOn').ariaPressed = song.clicks;
  $('undo').disabled = !before.length;
  tempo.show(song.tempo);
  showBars();
  showChord();
}

function showBars() {
  const rows = song.bars.map(({ degree, meter }, at) => {
    const chord = key.chords[degree];
    const { beats, groups } = METERS[meter];
    const face = make('button', chord.symbol.length > 6 ? 'face long' : 'face', { 'aria-pressed': at === chosen, 'aria-label': `Bar ${at + 1}, ${chord.symbol}` },
      make('b', '', {}, chord.symbol), make('span', '', {}, chord.roman));
    face.onclick = () => choose(at);
    const meters = make('select', '', { 'aria-label': `Meter of bar ${at + 1}` },
      ...METERS.map(({ name }) => make('option', '', {}, name)));
    meters.selectedIndex = meter;
    meters.onchange = () => change(() => { song.bars[at].meter = meters.selectedIndex; });
    const dots = make('div', 'dots', { 'aria-hidden': true }, ...Array.from({ length: beats }, (_, beat) => (
      make('i', groups.includes(beat) ? 'group' : ''))));
    const row = make('li', 'bar', { style: `--hue:${FUNCTIONS[chord.function].hue}` }, face, dots, meters);
    if (song.bars.length > 1) {
      const remove = make('button', 'remove', { 'aria-label': `Remove bar ${at + 1}` }, '×');
      remove.onclick = () => { chosen = -1; change(() => { song.bars.splice(at, 1); }); };
      row.append(remove);
    }
    return row;
  });
  if (song.bars.length < MOST_BARS) {
    const degree = Math.max(on, 0);
    const add = make('button', 'add', {}, make('b', '', {}, '+'), make('span', '', {}, `Add ${key.chords[degree].symbol}`));
    add.onclick = () => change(() => { song.bars.push({ degree, meter: song.bars.at(-1).meter }); });
    rows.push(make('li', '', {}, add));
  }
  // The buttons are new, so the focus goes back to the one in the same place.
  const inside = [...$('bars').querySelectorAll('button, select')].indexOf(document.activeElement);
  $('bars').replaceChildren(...rows);
  if (inside >= 0) $('bars').querySelectorAll('button, select')[inside]?.focus();
  const beat = lit;
  lit = -1;
  if (beat >= 0) lightBeat(beat);
}

// The chord that is heard, on the cards and on the piano, and where it leads.
function showChord() {
  const chord = key.chords[on];
  const most = chord ? Math.max(...chord.moves.map(({ pull }) => pull)) : 0;
  cards.forEach((card, degree) => {
    const move = chord?.moves[degree];
    const good = most > 0 && move.pull === most;
    card.classList.toggle('on', degree === on);
    card.classList.toggle('good', good);
    card.style.setProperty('--pull', most ? move.pull / most : 0);
    card.lastChild.textContent = degree === on ? 'now' : move?.tag ?? '';
    const { symbol, function: job } = key.chords[degree];
    card.setAttribute('aria-label', `${symbol}, ${FUNCTIONS[job].name}${good ? `, a good next chord: ${move.tag}` : ''}`);
  });
  lightPiano(chord?.keys ?? []);
  explain();
}

function lightPiano(numbers) {
  const hue = on >= 0 ? FUNCTIONS[key.chords[on].function].hue : 0;
  $('piano').style.setProperty('--hue', hue);
  for (const [number, button] of pianoKeys) button.classList.toggle('on', numbers.includes(number));
  // On a phone not all keys are in view. The chord is what matters, not the bass far below it.
  if (numbers.length) showKey(Math.max(...numbers));
}

// Where the piano is moved to, if it is wider than its place.
function movePiano(left, behavior) {
  const piano = $('piano');
  const end = piano.scrollWidth - piano.clientWidth;
  left = Math.min(Math.max(left, 0), end);
  piano.scrollTo({ left, behavior });
  $('lower').disabled = left <= 0;
  $('higher').disabled = left >= end;
}

// Move it so that this key is the last one in view, unless it is well in view already.
function showKey(number) {
  const { clientWidth, scrollLeft } = $('piano');
  const { offsetLeft, offsetWidth } = pianoKeys.get(number);
  const after = offsetLeft + offsetWidth;
  const seen = after <= scrollLeft + clientWidth && after - scrollLeft > 0.7 * clientWidth;
  movePiano(seen ? scrollLeft : after - clientWidth, 'instant');
}

// The next keys: as many whole ones as are in view.
function turnPiano(way) {
  const { clientWidth, scrollLeft } = $('piano');
  const wide = pianoKeys.get(43).offsetWidth;
  movePiano(scrollLeft + way * Math.floor(clientWidth / wide) * wide, matchMedia('(prefers-reduced-motion)').matches ? 'instant' : 'smooth');
}

function sentence(a, b, text) {
  return [make('b', '', {}, `${key.chords[a].symbol} → ${key.chords[b].symbol}`), ` ${text}`];
}

function explain() {
  const chord = key.chords[on];
  if (!chord) {
    $('why').replaceChildren(make('b', '', {}, 'Press a chord.'), ' Then see where it leads.');
  } else if (from >= 0 && from !== on) {
    $('why').replaceChildren(...sentence(from, on, key.chords[from].moves[on].why));
  } else {
    const { name, says } = FUNCTIONS[chord.function];
    $('why').replaceChildren(make('b', '', {}, `${chord.symbol} is ${name.toLowerCase()}.`), ` ${says}. The bright chords are good next ones.`);
  }
}

function preview(degree) {
  if (on >= 0 && degree !== on && !playing) $('why').replaceChildren(...sentence(on, degree, key.chords[on].moves[degree].why));
}

function moveTo(degree) {
  if (degree !== on) from = on;
  on = degree;
  showChord();
}

function change(edit, drags = false) {
  const was = write(song);
  edit();
  if (write(song) !== was && !(drags && dragging)) before = [...before, was].slice(-UNDO);
  dragging = drags;
  say('');
  show();
  save();
  tell(() => ({ song }));
}

function undo() {
  if (!before.length) return;
  const rest = before.slice(0, -1);
  chosen = -1;
  change(() => { song = read(before.at(-1)); });
  before = rest;
  show();
  say('Back to how it was before');
}

// ───────────────────────── playing ─────────────────────────

// What the shared part asks a page for.
const first = () => [{ song }];
const level = () => ($('volume').value / 100) ** 2;

function soundChord(degree) {
  const { pitch, scale, sevenths } = song;
  send({ tap: { pitch, scale, sevenths, degree } });
}

function press(degree) {
  if (chosen >= 0) {
    const at = chosen;
    change(() => { song.bars[at].degree = degree; });
    // While it plays, the bar is heard in its turn.
    if (playing) return;
  }
  soundChord(degree);
  if (playing) return;
  moveTo(degree);
  showBars();
}

function choose(at) {
  chosen = chosen === at ? -1 : at;
  if (chosen >= 0 && !playing) {
    soundChord(song.bars[at].degree);
    moveTo(song.bars[at].degree);
  }
  showBars();
  say(chosen >= 0 ? `Press a chord to put it into bar ${at + 1}` : '');
}

function strike(number) {
  send({ tap: { key: number } });
  const button = pianoKeys.get(number);
  button.classList.add('struck');
  clearTimeout(button.timer);
  button.timer = setTimeout(() => button.classList.remove('struck'), 250);
}

function showPlaying() {
  $('play').ariaPressed = playing;
  $('play').ariaLabel = playing ? 'Stop' : 'Play';
}

// A beat, counted through all bars, as its bar and its place there.
function placeOf(beat) {
  for (const [bar, { meter }] of song.bars.entries()) {
    if (beat < METERS[meter].beats) return { bar, beat };
    beat -= METERS[meter].beats;
  }
  return { bar: -1, beat: -1 };
}

function lightBeat(step) {
  $('bars').querySelector('.lit')?.classList.remove('lit');
  const { bar, beat } = step < 0 ? { bar: -1 } : placeOf(step);
  [...$('bars').children].forEach((row, at) => row.classList.toggle('sounding', at === bar));
  if (bar >= 0) $('bars').children[bar].querySelector('.dots').children[beat].classList.add('lit');
  return bar;
}

function light(step) {
  const bar = lightBeat(step);
  if (bar >= 0 && bar !== sounding && song.chords) moveTo(song.bars[bar].degree);
  sounding = bar;
}

let quiet;
function say(message) {
  $('status').textContent = message;
  clearTimeout(quiet);
  if (message) quiet = setTimeout(() => { $('status').textContent = ''; }, 6000);
}

async function share() {
  clearTimeout(saving);
  history.replaceState(null, '', `#${write(song)}`);
  try {
    await navigator.clipboard.writeText(location.href);
    say('Link copied. It holds the key and the bars.');
  } catch {
    say('This browser did not allow copying. The page’s address is the link.');
  }
}

function typed(event) {
  if (event.ctrlKey || event.metaKey || event.altKey || event.target.matches('select')) return;
  if (event.key === ' ') {
    // Everywhere on the page, so it must not press the button that has the focus as well. Enter still does.
    event.preventDefault();
    if (!event.repeat && event.type === 'keydown') toggle();
    return;
  }
  const chord = /^(?:Digit|Numpad)([1-7])$/.exec(event.code);
  if (chord && event.type === 'keydown' && !event.repeat && !event.shiftKey) press(chord[1] - 1);
}

build();
$('volume').value = store.get('volume') ?? 80;
const tempo = bindSlider($('tempo'), $('tempoText'), {
  unit: 'bpm', home: 100, onInput: (value) => change(() => { song.tempo = value; }, true),
});
// Taken and let go: what comes next is another change.
for (const event of ['pointerdown', 'change']) $('tempo').addEventListener(event, () => { dragging = false; }, true);
bindSlider($('volume'), $('volumeText'), {
  unit: '%', home: 80, onInput: (value) => { store.set('volume', value); setLevel(); },
});
show();
movePiano($('piano').scrollLeft, 'instant');

$('play').onclick = toggle;
$('lower').onclick = () => turnPiano(-1);
$('higher').onclick = () => turnPiano(1);
$('sevenths').onclick = () => change(() => { song.sevenths = !song.sevenths; });
$('chordsOn').onclick = () => change(() => { song.chords = !song.chords; });
$('clicksOn').onclick = () => change(() => { song.clicks = !song.clicks; });
$('undo').onclick = undo;
$('share').onclick = share;
document.addEventListener('keydown', typed);
document.addEventListener('keyup', typed);
// Another link opened in this tab changes only the part after the #.
addEventListener('hashchange', () => {
  const linked = read(location.hash.slice(1));
  if (linked) { chosen = -1; change(() => { song = linked; }); }
});
