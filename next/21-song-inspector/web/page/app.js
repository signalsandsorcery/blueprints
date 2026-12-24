// ───────────────────────── words ─────────────────────────

const $ = (id) => document.getElementById(id);
const RATE = 48000; // of every song

// Why a song is refused, for a person: what is wrong, and what to do.
const AGAIN = 'Get the file once more: download it again, or publish it again from Studio.';
const FAULT = 'Publish it again. If that gives the same answer, it is a fault in the program that wrote it: please send its makers the report.';
const NEWER = 'Update the player, or open it with a newer one.';
const DAMAGED = ['A part of the file is missing or has changed since it was written.', AGAIN];
const unknown = ['The song asks for something that this reader does not know. It was probably written by a newer program.', NEWER];
const WORDS = {
  ARCHIVE_MALFORMED: DAMAGED,
  CHUNK_HASH_MISMATCH: ['A piece of the sound is not what was written: the file has changed on its way.', AGAIN],
  MEMBER_HASH_MISMATCH: ['A sound in the song is not what was written: the file has changed on its way.', AGAIN],
  FLAC_DECODE_MISMATCH: ['A sound in the song cannot be read to its end.', AGAIN],
  FLAC_MEMBER_INVALID: ['A sound in the song is of a kind that songs do not use, or not as long as the song says.', FAULT],
  MEMBER_CODEC_MISMATCH: ['A sound in the song is stored in a way that does not belong to this version of songs.', FAULT],
  ASSET_SHA_MISMATCH: ['A scene and one of its transitions do not belong to the same recording.', FAULT],
  CHUNK_TABLE_INVALID: ['The list by which a player loads the song piece by piece is wrong.', FAULT],
  PROVENANCE_INVALID: ['The record of how the song’s sounds were made is missing or wrong.', FAULT],
  SCENE_COUNT_OUT_OF_RANGE: ['The song has fewer or more scenes than a song of its kind may have.', FAULT],
  BRIDGE_TRIMS_MIXED: ['At a transition one scene makes room for it and the other does not, so the music would stumble there.', FAULT],
  BRIDGE_TRIMS_UNEQUAL: ['At a transition the two scenes make room for different lengths, so the music would stumble there.', FAULT],
  TRIM_LONGER_THAN_JOIN: ['A scene makes more room than its transition is long, so there would be a hole in the music.', FAULT],
  TRIM_NOT_AT_SCENE_EDGE: ['A transition begins somewhere in a scene and not at its beginning or its end.', FAULT],
  SILENCE_ENTRANCE_TRIM: ['The beginning of a scene does not fit the sound that leads into it out of silence.', FAULT],
  SILENCE_EXIT_TRIM: ['The end of a scene does not fit the sound that leads out of it into silence.', FAULT],
  MISSING_REQUIRED_FEATURE: ['The song does not say what a player has to know to play it.', FAULT],
  UNKNOWN_KIND: unknown,
  UNKNOWN_REQUIRED_FEATURE: unknown,
  UNKNOWN_EDITS_VERSION: unknown,
  UNSUPPORTED_FORMAT_VERSION: ['The song is of another version than the ones this reader knows.', NEWER],
  SONG_OVER_PLAYER_LIMIT: ['The song is too large for this page. That does not mean that it is damaged.', 'Open it in a player on a computer.'],
};

const seconds = (frames) => {
  const tenths = Math.round((frames / RATE) * 10);
  return `${Math.floor(tenths / 600)}:${String(Math.floor(tenths / 10) % 60).padStart(2, '0')}.${tenths % 10}`;
};
const short = (frames) => (frames < RATE ? `${Math.round((frames / RATE) * 1000)} ms` : `${(frames / RATE).toFixed(1)} s`);
const size = (bytes) => (bytes < 1e6 ? `${Math.ceil(bytes / 1000)} kB` : `${(bytes / 1e6).toFixed(1)} MB`);
const level = (linear) => (linear < 1e-5 ? 'silent' : `${(20 * Math.log10(linear)).toFixed(1).replace('-', '−')} dB`);
const beats = ({ frames, bpm }) => {
  const count = (frames / RATE / 60) * bpm;
  return bpm && Math.abs(count - Math.round(count)) < 0.02 ? `${Math.round(count)} beats` : '';
};
const many = (count, word) => `${count} ${word}${count === 1 ? '' : 's'}`;

// ───────────────────────── one song ─────────────────────────

let asked = 0; // the song that was dropped last wins
let report = '';

// `refused` is why a file will not be read at all.
async function inspect(name, bytes, refused) {
  const mine = asked += 1;
  $('drop').classList.add('done');
  verdict('', 'Reading…');
  $('song').hidden = $('copy').hidden = true;
  let found = refused;
  if (found) { /* The file stays unread. */ } else if (!bytes.length) found = { words: ['The file is empty.', AGAIN] };
  // Every song begins as a ZIP archive does.
  else if (bytes[0] !== 0x50 || bytes[1] !== 0x4B) found = { words: ['This is not a song that Studio has published. Those end in .sasplay.', 'In Studio, publish the song first. A project or a sound file is something else.'] };
  else {
    try {
      found = await reader.open(bytes);
    } catch (error) {
      found = { words: ['The song could not be read to its end. This browser may not have enough memory for it.', 'Close other pages and try again, or open it in a player on a computer.'], message: error.message };
    }
  }
  if (mine !== asked) return;
  if (found.sound) show(name, bytes.length, found);
  else refuse(name, bytes.length, found);
  $('copy').hidden = false;
}

function verdict(kind, title, what = '', next = '') {
  const box = $('verdict');
  box.hidden = false;
  box.dataset.kind = kind;
  const [heading, first, second] = box.children;
  heading.textContent = title;
  first.textContent = what;
  second.textContent = next;
}

function refuse(name, bytes, { code, message = '', words = WORDS[code] ?? DAMAGED }) {
  const large = code === 'SONG_OVER_PLAYER_LIMIT';
  verdict('bad', large ? 'Too large for this page' : 'This song will not play', ...words);
  report = [`Song inspector: ${name}, ${size(bytes)}`, 'Refused.', ...words, `For its makers: ${[code, message].filter(Boolean).join(': ') || 'no more is known'}`].join('\n');
}

function element(tag, options = {}, ...children) {
  const made = Object.assign(document.createElement(tag), options);
  made.append(...children);
  return made;
}

// What is heard when the song plays by itself: each transition and then its scene, without the parts the transitions replace.
function routeOf({ scenes, joins, order, finalSilence }) {
  const between = (from, to) => joins.find((join) => join.from === from && join.to === to);
  const parts = [];
  order.forEach((scene, place) => {
    const [before, after] = [order[place - 1] ?? null, order[place + 1] ?? null];
    const [into, out] = [between(before, scene), between(scene, after)];
    const [from, to] = [into?.enterAt ?? 0, out?.leaveAt ?? scenes[scene].frames];
    if (into) parts.push({ join: into, frames: into.frames });
    parts.push({ scene, place, from, frames: Math.max(0, to - from) });
    if (after === null && out) parts.push({ join: out, frames: out.frames });
  });
  if (finalSilence) parts.push({ frames: finalSilence });
  return parts;
}

const NAMED = 8; // so many missing transitions are named one by one

function show(name, bytes, song) {
  const { scenes, joins, missing, order, stay, format } = song;
  const parts = routeOf(song);
  const whole = parts.reduce((sum, { frames }) => sum + frames, 0);
  const used = new Set(parts.map(({ join }) => join));
  const nameOf = (scene) => (scene === null ? 'silence' : scenes[scene].name);

  const tempos = [...new Set(scenes.map(({ bpm }) => bpm).filter(Boolean))].map((bpm) => +bpm.toFixed(2)).sort((a, b) => a - b);
  const facts = [
    ['File', name],
    ['Size', size(bytes)],
    ['Length', seconds(whole)],
    ['Scenes', String(scenes.length)],
    ['Tempo', tempos.length ? `${tempos.join(', ')} bpm` : 'not given'],
    ['Song version', String(format)],
  ];
  $('facts').replaceChildren(...facts.map(([word, value]) => element('div', {}, element('dt', { textContent: word }), element('dd', { textContent: value }))));

  const notes = scenes.map(({ peak }, scene) => [
    !order.includes(scene) && 'not in the order, but a listener can choose it',
    peak < 1e-5 && 'silent',
    peak >= 0.99997 && 'reaches full level: listen whether it is distorted',
    stay && order[stay.place] === scene && `a listener can stay from ${seconds(stay.from)} to ${seconds(stay.to)}`,
  ].filter(Boolean));
  $('scenes').tBodies[0].replaceChildren(...scenes.map((scene, n) => element('tr', {},
    element('th', { scope: 'row' }, scene.name, ...notes[n].map((note) => element('small', { textContent: note }))),
    element('td', {}, seconds(scene.frames), element('small', { textContent: beats(scene) })),
    element('td', { textContent: scene.bpm ? `${+scene.bpm.toFixed(2)} bpm` : '–' }),
    element('td', { textContent: level(scene.peak) }),
    element('td', { textContent: level(scene.rms) }))));

  const lacks = missing.slice(0, NAMED).map(([from, to]) => `Missing: ${nameOf(from)} to ${nameOf(to)}. A listener cannot go that way.`);
  if (missing.length > NAMED) lacks.push(`Missing: ${missing.length - NAMED} more`);
  $('missing').replaceChildren(...lacks.map((line) => element('span', { textContent: line })));

  // Only a scene that meets itself can do without a sound of its own: it goes round as it is.
  const loudest = (join) => (join.frames || join.from !== join.to ? level(join.peak) : 'none needed');
  const ends = [...scenes.keys(), null];
  const cell = (from, to) => {
    const join = joins.find((one) => one.from === from && one.to === to);
    if (!join) return element('td', { textContent: '–', className: 'none' });
    return element('td', {
      textContent: short(join.frames), className: used.has(join) ? 'heard' : '',
      title: `${nameOf(from)} to ${nameOf(to)}: loudest ${loudest(join)}${used.has(join) ? ', heard when the song plays by itself' : ''}`,
    });
  };
  $('joins').replaceChildren(
    element('thead', {}, element('tr', {}, element('th', { textContent: 'from ↓ to →' }), ...ends.map((to) => element('th', { scope: 'col', textContent: nameOf(to) })))),
    element('tbody', {}, ...[null, ...scenes.keys()].map((from) => element('tr', {}, element('th', { scope: 'row', textContent: nameOf(from) }), ...ends.map((to) => cell(from, to))))),
  );

  $('song').hidden = false; // first, so that the pictures have a size
  drawRoute(parts, scenes, whole);
  verdict('good', 'This song is whole', `${many(scenes.length, 'scene')} and ${many(joins.length, 'transition')}: every sound is there and is what was written, and all fit together.`);
  report = [
    `Song inspector: ${name}, ${size(bytes)}`, `Whole. Length ${seconds(whole)}, song version ${format}, id ${song.id}`, '',
    'Scenes: length, tempo, loudest, average',
    ...scenes.map((scene, n) => `${n + 1}. ${scene.name}: ${seconds(scene.frames)}, ${scene.bpm ?? '–'}, ${level(scene.peak)}, ${level(scene.rms)}${notes[n].map((note) => `; ${note}`).join('')}`), '',
    `Order: ${order.map(nameOf).join(', ')}`, '',
    'Transitions', ...joins.map((join) => `${nameOf(join.from)} to ${nameOf(join.to)}: ${short(join.frames)}, ${loudest(join)}${used.has(join) ? ', heard' : ''}`), ...lacks,
  ].join('\n');
}

function drawRoute(parts, scenes, whole) {
  $('route').replaceChildren(...parts.map(({ scene, join, from, frames }) => {
    const share = `${(100 * frames) / whole}%`;
    if (scene === undefined) return element('span', { className: join ? 'join' : 'rest', style: `flex-basis: ${share}`, title: join ? `transition, ${short(frames)}` : `silence, ${short(frames)}` });
    const canvas = element('canvas', { ariaHidden: 'true' });
    const box = element('div', { className: 'scene', style: `flex-basis: ${share}` }, canvas, element('b', { textContent: scenes[scene].name }), element('small', { textContent: seconds(frames) }));
    reader.peaks(scenes[scene].clip, 1000).then((peaks) => drawWave(canvas, peaks, from / scenes[scene].frames, (from + frames) / scenes[scene].frames), () => {});
    return box;
  }));
}

// The part of a scene that is heard, as its lowest and highest samples.
function drawWave(canvas, peaks, from, to) {
  const draw = () => {
    const dense = devicePixelRatio || 1;
    const [width, height] = [canvas.clientWidth, canvas.clientHeight].map((side) => Math.round(side * dense));
    if (!width || !height) return;
    Object.assign(canvas, { width, height });
    const pen = canvas.getContext('2d');
    pen.fillStyle = getComputedStyle(canvas).color;
    const points = peaks.length / 2;
    const at = (x) => Math.min(points - 1, Math.floor((from + ((to - from) * x) / width) * points));
    for (let x = 0; x < width; x++) {
      let [low, high] = [0, 0];
      for (let n = at(x); n <= Math.max(at(x), at(x + 1) - 1); n++) [low, high] = [Math.min(low, peaks[2 * n]), Math.max(high, peaks[2 * n + 1])];
      const top = ((1 - high) / 2) * height;
      pen.fillRect(x, top, 1, Math.max(dense, ((high - low) / 2) * height));
    }
  };
  new ResizeObserver(draw).observe(canvas);
}

// ───────────────────────── hands ─────────────────────────

const MOST_BYTES = 512 * 2 ** 20; // what the reader takes, see room() in src/lib.rs
async function take(file) {
  if (!file) return;
  let bytes;
  try {
    bytes = await fileBytes(file, MOST_BYTES);
  } catch (error) {
    if (error.size) {
      const message = `storedBytes: the song is ${error.size} bytes; this player opens up to ${MOST_BYTES}`;
      return inspect(file.name, { length: error.size }, { code: 'SONG_OVER_PLAYER_LIMIT', message });
    }
    verdict('bad', 'This file cannot be read', 'The browser does not let the page open it. It may be a folder, or it has been moved.');
    return;
  }
  await inspect(file.name, bytes);
}

for (const id of ['open', 'choose']) $(id).onclick = () => $('file').click();
$('file').onchange = () => {
  take($('file').files[0]);
  $('file').value = ''; // so that the same file can be chosen again
};
addEventListener('dragover', (event) => {
  event.preventDefault();
  $('drop').classList.add('over');
});
addEventListener('dragleave', (event) => { if (!event.relatedTarget) $('drop').classList.remove('over'); });
addEventListener('drop', (event) => {
  event.preventDefault();
  $('drop').classList.remove('over');
  take(event.dataTransfer.files[0]);
});
$('example').onclick = () => inspect('example.sasplay', bytesOf('song-file'));
$('damaged').onclick = () => {
  const bytes = bytesOf('song-file');
  bytes[bytes.length >> 1] ^= 1; // one bit, in the middle of a sound
  inspect('damaged.sasplay', bytes);
};
$('copy').onclick = async () => {
  let done = 'Copied';
  try { await navigator.clipboard.writeText(report); } catch { done = 'The browser did not copy it'; }
  $('copy').textContent = done;
  setTimeout(() => { $('copy').textContent = 'Copy the report'; }, 2000);
};
