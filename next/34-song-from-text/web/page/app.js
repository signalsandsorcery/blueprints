// ───────────────────────── the text and its song ─────────────────────────

// Two workers run the engine's module beside the page. One reads the text at every key, which takes no time. The other one
// makes the song, which takes seconds. When the text has changed meanwhile, that one is let go and another one begins.
const WORKER = `
let engine;
onmessage = ({ data: { wasm, id, words, make } }) => {
  if (wasm) {
    engine = new WebAssembly.Instance(new WebAssembly.Module(wasm)).exports;
    return;
  }
  const bytes = new TextEncoder().encode(words);
  const at = engine.room(bytes.length);
  if (at) new Uint8Array(engine.memory.buffer, at, bytes.length).set(bytes);
  const length = make ? engine.compose() : engine.check();
  const answer = JSON.parse(new TextDecoder().decode(new Uint8Array(engine.memory.buffer, engine.text(), length)));
  const song = make && answer.song ? new Uint8Array(engine.memory.buffer, engine.song(), engine.song_bytes()).slice() : undefined;
  postMessage({ id, words, answer, song }, song ? [song.buffer] : []);
};`;
function newWorker(answered) {
  // A data: address and not a blob: one, as for the worklet.
  const worker = new Worker(`data:text/javascript,${encodeURIComponent(WORKER)}`);
  worker.postMessage({ wasm });
  worker.onmessage = ({ data }) => answered(data);
  worker.onerror = () => say('This browser cannot run the part that makes the song.');
  return worker;
}

const paper = $('words');
const QUIET_MS = 500; // so long after the last key the song is made
contextRate = 48000; // the rate of every song

const tunes = [...document.querySelectorAll('[data-tune]')].map((one) => ({ name: one.dataset.tune, own: one.textContent.trim(), now: undefined }));
let tune = tunes[0];
let made; // the last song that could be made: { answer, words, song, version, name }
let read = {}; // what the engine says of the text that is there
let asked = 0;
let versions = 0;
let making; // the words that a song is made of now
let maker;
let soon; // a timer

const reader = newWorker(({ id, answer }) => {
  if (id !== asked) return; // there is another text by now
  read = answer;
  // The text from the last visit may have a mistake: then there is no song yet that Play could wait for.
  if (!made && read.song === false && playing) press();
  clearTimeout(soon);
  if (made?.words === paper.value) made.name = tune.name;
  if (making !== undefined && making !== paper.value) {
    making = undefined;
    maker.terminate();
    maker = undefined;
  }
  // The text without a mistake may be the one whose song is there, or is being made.
  if (read.song && made?.words !== paper.value && making === undefined) soon = setTimeout(make, made ? QUIET_MS : 0);
  show();
});

function make() {
  making = paper.value;
  maker ??= newWorker(({ words, answer, song }) => {
    making = undefined;
    if (answer.song) {
      const was = made;
      made = { answer, words, song, version: versions += 1, name: tune.name };
      match();
      give(was);
    } else {
      read = answer; // too loud, for example: only the whole song shows it
      wanted = undefined;
      if (playing && !now) setPlaying(false);
    }
    show();
  });
  maker.postMessage({ words: making, make: true });
  show();
}

// The buttons at once, and what the engine says a moment later.
function changed() {
  said = '';
  tune.now = paper.value;
  tune.touched ||= paper.value !== tune.own;
  keep();
  write();
  showButtons();
  reader.postMessage({ id: asked += 1, words: paper.value });
}
paper.oninput = () => {
  tune.touched = true;
  changed();
};

// The texts are kept in this browser, so a reload loses none.
const KEPT = 'song-from-text';
function keep() {
  try {
    localStorage.setItem(KEPT, JSON.stringify({ tune: tune.name, texts: Object.fromEntries(tunes.filter((one) => one.now !== undefined && one.now !== one.own).map((one) => [one.name, one.now])) }));
  } catch { /* A browser that keeps nothing: the page works all the same. */ }
}
function kept() {
  try {
    const { tune: last, texts } = JSON.parse(localStorage.getItem(KEPT));
    for (const one of tunes) if (typeof texts[one.name] === 'string') one.now = texts[one.name];
    tune = tunes.find((one) => one.name === last) ?? tune;
  } catch { /* Nothing is kept yet. */ }
}

function choose(one) {
  tune = one;
  paper.value = one.now ?? one.own;
  paper.scrollTop = paper.scrollLeft = 0;
  changed();
}

// ───────────────────────── playing ─────────────────────────

const first = () => (made ? [{ song: made.song, version: made.version }] : []);
const level = () => 1;

let wanted; // what begins as soon as there are a song and the sound: a scene, or null for the whole song
let now; // the scene that is heard: { scene, place, frame, frames }
let waits; // the scene that is heard next, because somebody pressed it
let runs = 0; // how often the song was begun: a report says which time it is of
let giving = 0; // songs that are on their way to the audio thread

function begin() {
  if (wanted === undefined || giving || !live || !made) return;
  send({ play: true, scene: wanted, run: runs += 1 });
  wanted = undefined;
}

async function press(scene) {
  if (playing && scene === undefined) {
    wanted = undefined;
    setPlaying(false);
    if (live) send({ play: false });
    return;
  }
  if (playing && now) {
    // The scene that plays takes back the one that waits.
    waits = scene === now.scene ? undefined : scene;
    show();
    return send({ play: true, scene });
  }
  if (!made && read.song === false) return say('Mend the mistake first. Then there is a song to play.');
  wanted = scene ?? null;
  if (playing) return begin(); // it has not begun yet
  setPlaying(true);
  requestAnimationFrame(follow);
  const mine = presses;
  try { await open(); } catch { return; } // open() has said why
  if (mine === presses) begin();
}

// Another song is there. While one plays, the new one begins with the scene that was changed.
//
// The audio thread reads it, which takes longer than a block lasts. Browsers go on asking for sound meanwhile, and what they
// asked for in vain would come later: from then on a Stop would be heard a second after the press. So the context rests.
async function give(was) {
  if (!live) return; // the sound takes it when it starts: see first()
  const { song, version } = made;
  const { context, node } = live;
  if (playing && wanted === undefined) wanted = changedScene(was);
  now = waits = undefined;
  giving += 1;
  const silent = told(node, (data) => data.silent);
  node.port.postMessage({ hush: true });
  await silent;
  // Either can fail when the browser has taken the sound away meanwhile. The next press makes a new one.
  await Promise.race([context.suspend().catch(() => {}), sleepFor(300)]);
  const there = told(node, (data) => data.version === version && data.what === undefined);
  node.port.postMessage({ song, version });
  await there;
  context.resume().catch(() => {});
  giving -= 1;
  begin();
}
const sleepFor = (ms) => new Promise((done) => setTimeout(done, ms));
// Until the engine says so, and no longer than a second: a browser may keep messages back while it rests.
const told = (node, is) => Promise.race([sleepFor(1000), new Promise((done) => {
  node.port.addEventListener('message', function hear({ data }) {
    if (!is(data)) return;
    node.port.removeEventListener('message', hear);
    done();
  });
})]);

// The lines of each scene, without what is only a remark. What stands before the first one is for all of them.
function blocks({ words, answer }) {
  const lines = words.split('\n').map((line) => line.trim());
  const of = (from, to) => lines.slice(from, to).filter((line) => line && !line.startsWith('#') && !line.startsWith('order')).join('\n');
  const starts = answer.scenes.map(({ line }) => line - 1);
  return { head: of(0, starts[0]), scenes: starts.map((from, n) => of(from, starts[n + 1])) };
}
function changedScene(was) {
  const [before, after] = [blocks(was), blocks(made)];
  const { scenes, order } = made.answer;
  const here = Math.max(0, scenes.findIndex(({ name }) => name === was.answer.scenes[now?.scene]?.name));
  if (before.head !== after.head) return here;
  const other = after.scenes.findIndex((text, n) => order.includes(n) && !before.scenes.includes(text));
  return other < 0 ? here : other;
}

// The shared part calls this when a report of the engine is heard, and without one when the browser took the sound away.
function light(_, report) {
  if (!report) now = waits = undefined;
  else if (report.what === 2) {
    if (report.run !== runs || wanted !== undefined) return;
    now = waits = undefined;
    if (playing) setPlaying(false);
  } else if (report.version !== made.version) return; // of the song before this one
  else if (report.what === 1) waits = report.scene < 0 ? undefined : report.scene;
  else {
    now = report;
    if (waits === now.scene) waits = undefined;
    bring(now.scene);
    // In this picture, and then in every one until it stops: one round of them, however many scenes follow.
    if (!drawing) draw();
  }
  show();
}

// ───────────────────────── what is seen ─────────────────────────

const HUES = [28, 205, 150, 280, 50, 330, 180, 100]; // one for each track
let said = '';
function say(words) {
  said = words;
  showStatus();
}
const seconds = (frames) => {
  const whole = Math.round(frames / 48000);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
};
function showStatus() {
  let words = said;
  if (!words && making !== undefined) words = made && playing ? 'Making it anew. The song before plays on.' : 'Making the song, a few seconds…';
  if (!words && read.song === false) words = made ? 'Play has the song from before the mistake.' : '';
  if (!words && made) words = `${made.answer.scenes.length} scenes, ${seconds(made.answer.frames)}`;
  $('status').textContent = words;
}

const showPlaying = () => {
  $('play').setAttribute('aria-pressed', playing);
  $('play').setAttribute('aria-label', playing ? 'Stop' : 'Play');
  if (playing) said = '';
  show();
};

const button = (words, pressed) => {
  const one = document.createElement('button');
  one.textContent = words;
  one.onclick = pressed;
  return one;
};
for (const one of tunes) $('tunes').append(button(one.name, () => choose(one)));

let shownSong; // the version whose scenes have their buttons
function show() {
  showStatus();
  tunes.forEach((one, n) => $('tunes').children[n + 1].setAttribute('aria-pressed', one === tune));
  const answer = made?.answer;
  if (answer && shownSong !== made.version) {
    shownSong = made.version;
    $('scenes').replaceChildren($('scenesName'), ...answer.scenes.map(({ name }, scene) => button(name, () => press(scene))));
    $('order').lastElementChild.replaceChildren(...answer.order.map((scene) => {
      const one = document.createElement('li');
      one.textContent = answer.scenes[scene].name;
      one.style.flexGrow = answer.scenes[scene].bars;
      return one;
    }));
  }
  [...$('scenes').children].slice(1).forEach((one, scene) => {
    one.disabled = !answer.order.includes(scene);
    one.classList.toggle('now', now?.scene === scene);
    one.classList.toggle('waits', waits === scene);
    if (now?.scene === scene) one.setAttribute('aria-current', 'true'); else one.removeAttribute('aria-current');
    one.title = waits === scene ? 'Comes next' : '';
  });
  [...$('order').lastElementChild.children].forEach((one, place) => {
    one.classList.toggle('now', now?.place === place);
    if (now?.place !== place) one.style.removeProperty('--at');
  });
  showButtons();
  showMistake();
}
function showButtons() {
  $('save').disabled = made?.words !== paper.value;
  $('over').disabled = paper.value === tune.own;
  $('undo').disabled = $('redo').disabled = !tune.touched;
}

// The text once more under the field, in colours. The field's own letters are not seen, only its caret and what is marked.
const lights = HUES.map((hue) => {
  const one = document.createElement('b');
  one.className = 'light';
  one.style.setProperty('--hue', hue);
  one.hidden = true;
  return one;
});
const mark = document.createElement('b');
mark.className = 'wrong';
mark.hidden = true;
let rows = []; // the line of the text that is under each line of the song that plays, or -1

function write() {
  const lines = paper.value.split('\n');
  const tracks = lines.map((line) => line.match(/^\s*track\s+(\S+)/)?.[1]).filter(Boolean);
  const drawn = lines.map((line) => {
    const row = document.createElement('div');
    const [, space, word, rest] = line.match(/^(\s*)(\S*)(.*)$/s);
    const one = document.createElement('i');
    one.textContent = word;
    let after = rest;
    if (word.startsWith('#')) row.className = 'remark';
    else if (['tempo', 'track', 'scene', 'order'].includes(word)) one.className = 'word';
    const track = tracks.indexOf(word === 'track' ? rest.trim().split(/\s/)[0] : word);
    if (word === 'track' && track >= 0) {
      const [, gap, name, more] = rest.match(/^(\s*)(\S+)(.*)$/s);
      const named = document.createElement('i');
      named.textContent = name;
      named.className = 'track';
      named.style.setProperty('--hue', HUES[track % HUES.length]);
      row.append(space, one, gap, named);
      after = more;
    } else {
      if (track >= 0 && !one.className) {
        one.className = 'track';
        one.style.setProperty('--hue', HUES[track % HUES.length]);
      }
      row.append(space, one);
    }
    row.append(after || '​'); // an empty line is as high as any
    return row;
  });
  $('shown').replaceChildren(...drawn, mark, ...lights);
  $('numbers').replaceChildren(...lines.map((_, n) => Object.assign(document.createElement('div'), { textContent: n + 1 })));
  mark.hidden = true;
  match();
  scrolled();
}

// Lights go on where nothing has changed: before the first line that differs, and after the last one.
function match() {
  const [old, lines] = [made?.words ?? '', paper.value].map((words) => words.split('\n'));
  let top = 0;
  while (top < old.length && old[top] === lines[top]) top += 1;
  let end = 0;
  while (end < old.length - top && end < lines.length - top && old.at(-1 - end) === lines.at(-1 - end)) end += 1;
  rows = old.map((_, n) => (n < top ? n : n >= old.length - end ? n + lines.length - old.length : -1));
  for (const one of lights) one.at = undefined;
}

// Where a word stands, by its line and column as the engine counts them: from 1, and in letters.
function placeOf(row, column, letters) {
  const line = $('shown').children[row];
  const all = [...line.textContent];
  let from = all.slice(0, column - 1).join('').length;
  let to = from + all.slice(column - 1, column - 1 + letters).join('').length;
  const range = document.createRange();
  range.selectNodeContents(line);
  const walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
  for (let node = walk.nextNode(), left = true; node; node = walk.nextNode()) {
    if (left && from <= node.length) { range.setStart(node, from); left = false; }
    if (to <= node.length) { range.setEnd(node, to); break; }
    from -= node.length;
    to -= node.length;
  }
  const box = range.getBoundingClientRect();
  const sheet = $('shown').getBoundingClientRect();
  return { left: box.left - sheet.left, top: line.offsetTop, width: box.width };
}
function put(one, { left, top, width }) {
  one.style.left = `${left}px`;
  one.style.top = `${top}px`;
  one.style.width = `${Math.max(8, width)}px`;
  one.hidden = false;
}

function showMistake() {
  const { song, line, column, letters } = read;
  const what = read.what?.replaceAll(/`(.*?)`/g, '“$1”');
  const wrong = song === false;
  paper.setAttribute('aria-invalid', wrong);
  mark.hidden = !(wrong && line);
  const at = $('mistake');
  at.classList.toggle('bad', wrong);
  let words = 'Change a note, and you hear it a few seconds later.';
  if (wrong) words = line ? `Line ${line}, column ${column}: ${what}` : what[0].toUpperCase() + what.slice(1);
  if (at.textContent !== words) {
    at.textContent = words;
    // A press leads to the place.
    if (wrong && line) at.replaceChildren(button(words, () => {
      const before = paper.value.split('\n').slice(0, line - 1).join('\n').length + (line > 1 ? 1 : 0);
      const row = [...paper.value.slice(before).split('\n')[0]];
      const from = before + row.slice(0, column - 1).join('').length;
      paper.focus();
      paper.setSelectionRange(from, from + row.slice(column - 1, column - 1 + letters).join('').length);
    }));
  }
  if (wrong && line && line <= $('shown').children.length) put(mark, placeOf(line - 1, column, letters));
}

// The light in the text: for each track the step that is heard.
let drawing = false;
function draw() {
  drawing = Boolean(now && live);
  if (!drawing) {
    for (const one of lights) one.hidden = true;
    return;
  }
  const { scenes, barFrames } = made.answer;
  const scene = scenes[now.scene];
  const frames = heardFrame(live) - now.frame;
  const bar = frames / barFrames;
  const used = new Set();
  if (bar >= 0 && bar < scene.bars) {
    for (const { track, line, bars, steps } of scene.parts) {
      const at = bar % bars;
      const step = steps.findLast(([start]) => start <= at + 1e-9);
      const row = rows[line - 1] ?? -1;
      if (!step || row < 0) continue;
      const light = lights[track];
      used.add(light);
      const key = `${row} ${step[1]}`;
      if (light.at !== key || light.hidden) {
        light.at = key;
        put(light, placeOf(row, step[1], step[2]));
      }
    }
  }
  for (const one of lights) if (!used.has(one)) one.hidden = true;
  const place = $('order').lastElementChild.children[now.place];
  // In whole hundredths: drawn sixty times a second it would take the time that the maker needs.
  const at = (Math.min(1, Math.max(0, frames / now.frames))).toFixed(2);
  if (place && place.style.getPropertyValue('--at') !== at) place.style.setProperty('--at', at);
  requestAnimationFrame(draw);
}

// The text moves along with the song, unless somebody writes in it.
function bring(scene) {
  if (document.activeElement === paper) return;
  const { line, parts } = made.answer.scenes[scene];
  const [top, end] = [rows[line - 1], rows[Math.max(line, ...parts.map((part) => part.line)) - 1]].map((row) => $('shown').children[row]);
  if (!top || !end) return;
  const [from, to] = [top.offsetTop, end.offsetTop + end.offsetHeight];
  if (from < paper.scrollTop || to > paper.scrollTop + paper.clientHeight) paper.scrollTo({ top: from - 12, behavior: 'smooth' });
}
function scrolled() {
  $('shown').style.transform = `translate(${-paper.scrollLeft}px, ${-paper.scrollTop}px)`;
  $('numbers').style.transform = `translateY(${-paper.scrollTop}px)`;
}
paper.onscroll = scrolled;
// Another width or letter size moves the words.
new ResizeObserver(() => {
  for (const one of lights) one.at = undefined;
  showMistake();
}).observe(paper);

// ───────────────────────── the buttons ─────────────────────────

$('play').onclick = () => press();

// The field's own undo, so that the keys for it and these buttons walk the same way.
function inField(command, words) {
  const was = document.activeElement;
  paper.focus({ preventScroll: true });
  if (words !== undefined) paper.select();
  document.execCommand(command, false, words);
  if (was !== paper) paper.blur(); // no keyboard comes up on a phone
}
$('undo').onclick = () => inField('undo');
$('redo').onclick = () => inField('redo');
$('over').onclick = () => {
  inField('insertText', tune.own);
  paper.scrollTop = paper.scrollLeft = 0;
  say('This is the tune as it was. Undo brings yours back.');
};

$('save').onclick = () => {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([made.song], { type: 'application/vnd.sasplay' }));
  link.download = `${made.name.toLowerCase().replaceAll(' ', '-')}.sasplay`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60000);
  say(`Saved as ${link.download}`);
};

document.addEventListener('keydown', (event) => {
  if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !event.repeat) {
    event.preventDefault();
    press();
  }
  if (event.key !== ' ' || event.repeat || event.target === paper || event.target.closest?.('summary, a')) return;
  event.preventDefault();
  press();
});
// A button takes Space when it is let go.
document.addEventListener('keyup', (event) => { if (event.key === ' ' && event.target.closest?.('button')) event.preventDefault(); });

kept();
choose(tune);
showPlaying();
