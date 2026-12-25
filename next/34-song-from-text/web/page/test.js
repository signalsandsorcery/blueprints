// ───────────────────────── this page's own checks ─────────────────────────

const status = () => $('status').textContent;
async function wait(is, ms = 15000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(20)) if (is()) return true;
  return is();
}
const type = (words) => {
  paper.value = words;
  paper.dispatchEvent(new Event('input'));
};
const own = (name) => tunes.find((one) => one.name === name).own;
const ready = () => wait(() => made?.words === paper.value && making === undefined, 30000);
const sceneButton = (name) => [...$('scenes').children].find((one) => one.textContent === name);
const silence = () => live?.volume.gain.setValueAtTime(0, 0);
const loudest = (samples) => samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);

// One closed hat on every beat: a sound for each step, with silence before the next.
const TICKS = 'tempo 60\ntrack d kit\nscene A 8 bars\nd h h h h\norder A';
const CLICKS = 'tempo 240\ntrack d kit\nscene One 1 bar\nd h h h h\nscene Two 1 bar\nd h h h h\norder One Two One Two One Two One Two One Two';

async function theText() {
  // As after a visit that ended with a mistake in the text: no song has been made yet.
  await ready();
  const first = made;
  type('tempo');
  await wait(() => read.song === false);
  made = undefined;
  $('play').click();
  await sleep(50);
  check('without any song Play does not pretend, and says why', !playing && /Mend/.test(status()), status());
  made = first;
  type(own('Night drive'));
  await wait(() => read.song);
  type(own('Night drive'));
  const began = performance.now();
  check('the example becomes a song', await ready(), `${((performance.now() - began) / 1000).toFixed(1)} s, ${made?.song.length} bytes; ${status()}`);
  const before = made.version;

  type(own('Night drive').replace('ab4 . f4', 'x9 . f4'));
  await wait(() => read.song === false);
  const box = mark.getBoundingClientRect();
  const letter = placeOf(16, 1, 20).width / 20; // of many: a browser may round each box to whole pixels
  check('a mistake is marked in its line', !mark.hidden && read.line === 17 && mark.offsetTop === 16 * 24 && Math.abs(box.width - 2 * letter) < 2, `line ${read.line}, column ${read.column}, ${(box.width / letter).toFixed(1)} letters wide`);
  check('and said in words', $('mistake').textContent.startsWith('Line 17, column 13: ') && !$('mistake').textContent.includes('`'), $('mistake').textContent);
  check('Play keeps the song from before it, and Save waits', made.version === before && $('save').disabled && !$('play').disabled, status());
  $('mistake').querySelector('button').click();
  check('a press on the words leads to the place', document.activeElement === paper && paper.value.slice(paper.selectionStart, paper.selectionEnd) === 'x9', paper.value.slice(paper.selectionStart, paper.selectionEnd));
  paper.blur();

  // Letters that take two places in a script: the whole word is marked, not half of it.
  type('tempo 60\ntrack a saw\nscene 𝄞𝄞𝄞 4 bars\na c2\norder A');
  await wait(() => read.line === 3);
  const there = document.createRange();
  const last = [...$('shown').children[2].childNodes].findLast((node) => node.textContent.includes('𝄞'));
  there.setStart(last, last.textContent.indexOf('𝄞'));
  there.setEnd(last, last.textContent.lastIndexOf('𝄞') + 2);
  const [drawn, wanted] = [mark, there].map((one) => one.getBoundingClientRect());
  $('mistake').querySelector('button')?.click();
  const chosen = paper.value.slice(paper.selectionStart, paper.selectionEnd);
  check('a word of letters with two halves is marked whole', !mark.hidden && Math.abs(drawn.left - wanted.left) < 1 && Math.abs(drawn.width - wanted.width) < 1 && chosen === '𝄞𝄞𝄞', `${drawn.width.toFixed(1)} of ${wanted.width.toFixed(1)} px, "${chosen}": ${$('mistake').textContent}`);
  paper.blur();
  type('');
  await wait(() => /tempo/.test(read.what));
  check('an empty text is a mistake like any other', !mark.hidden, $('mistake').textContent);
  type(own('Night drive').replace('lead  bell -4', 'lead  bell 12').replace('keys  soft -2', 'keys  soft 12').replace('bass  saw -3', 'bass  saw 12'));
  await wait(() => read.song);
  await wait(() => read.song === false, 30000);
  check('a song that is too loud is named, though its text is right', /loud/.test($('mistake').textContent) && made.version === before, $('mistake').textContent);

  // Line on line, letter on letter.
  type(own('Night drive'));
  await ready();
  const [field, sheet] = [paper, $('shown')].map((one) => getComputedStyle(one));
  const same = ['fontFamily', 'fontSize', 'lineHeight', 'letterSpacing', 'tabSize'].filter((what) => field[what] !== sheet[what]);
  const lines = paper.value.split('\n').length;
  check('the drawn text lies under the field, letter on letter', !same.length && Math.abs(paper.scrollHeight - 24 - lines * 24) <= 1 && sheet.lineHeight === '24px'
    && Math.abs($('shown').getBoundingClientRect().left - paper.getBoundingClientRect().left - 8 + paper.scrollLeft) < 0.6, `${lines} lines, ${paper.scrollHeight} px high ${same}`);
}

async function theTunes() {
  const buttons = [...$('tunes').querySelectorAll('button')];
  const mine = own('Night drive').replace('tempo 104', 'tempo 90');
  type(mine);
  for (const name of ['Slow rain', 'Toy parade']) {
    buttons.find((one) => one.textContent === name).click();
    check(`${name} is a song`, await ready(), `${status()}; ${$('mistake').textContent}`);
  }
  buttons[0].click();
  check('a tune that was changed is still changed when one comes back to it', paper.value === mine, paper.value.split('\n')[1]);
  check('and it is kept for the next visit', JSON.parse(localStorage.getItem(KEPT)).texts['Night drive'] === mine, KEPT);
  $('over').click();
  const reset = paper.value === own('Night drive');
  $('undo').click();
  check('Start over brings the tune as it was, and Undo the change', reset && paper.value === mine, `${reset}, ${paper.value.split('\n')[1]}`);
  $('redo').click();
  check('Redo too', paper.value === own('Night drive') && $('over').disabled, paper.value.split('\n')[1]);
}

// What the engine told of, with the frame of the context.
async function reports() {
  const { node } = await open();
  const all = [];
  node.port.addEventListener('message', ({ data }) => { if (data.what !== undefined) all.push(data); });
  return all;
}

async function thePlaying() {
  type(own('Night drive'));
  await ready();
  const told = await reports();
  silence();
  $('play').click();
  check('Play begins with the order\'s first scene', await wait(() => now) && now.place === 0 && sceneButton('Verse').classList.contains('now'), `scene ${now?.scene}`);
  await sleep(600);
  const lit = lights.filter((one) => !one.hidden);
  check('each track of the scene has its light in the text', lit.length === 3 && lit.every((one) => one.offsetTop >= 216 && one.offsetTop < 288), `${lit.length} lights, on ${lit.map((one) => one.offsetTop / 24 + 1).join(', ')}`);
  sceneButton('End').click();
  check('a scene that was pressed waits', await wait(() => sceneButton('End').classList.contains('waits') && told.some(({ what, scene }) => what === 1 && scene === 2), 2000), 'End');
  sceneButton('Verse').click();
  check('the scene that plays takes it back', await wait(() => told.at(-1).what === 1 && told.at(-1).scene === -1 && waits === undefined, 2000), `${waits}`);
  $('play').click();
  check('Stop is silence and no light', await wait(() => !now && !playing && lights.every((one) => one.hidden), 1000), status());

  // A short song, to its end.
  type(CLICKS);
  await ready();
  told.length = 0;
  $('play').click();
  await wait(() => now);
  sceneButton('Two').click();
  check('it ends by itself, and the page shows it', await wait(() => !playing, 16000) && !now, `${told.filter(({ what }) => what === 0).length} scenes`);
  const begins = told.filter(({ what }) => what === 0);
  const off = begins.slice(1).map(({ frame }, n) => frame - begins[n].frame - begins[n].frames);
  check('each scene begins on the frame where the one before it ends', begins.length === 10 && off.every((x) => x === 0), `${begins.length} scenes, ${off}`);

  // Pressing a scene while nothing plays.
  told.length = 0;
  sceneButton('Two').click();
  check('a scene pressed before Play begins the song there', await wait(() => now) && now.scene === 1 && playing, `scene ${now?.scene}`);
  $('play').click();
  await wait(() => told.at(-1)?.what === 2);
}

// Lights that are drawn once for each picture, also after many scenes.
async function theDrawing() {
  type(CLICKS);
  await ready();
  silence();
  $('play').click();
  await wait(() => now?.place === 6);
  const real = window.requestAnimationFrame;
  let asked = 0;
  window.requestAnimationFrame = (next) => real((at) => { if (next === draw) asked += 1; next(at); });
  await sleep(500);
  window.requestAnimationFrame = real;
  check('after seven scenes the lights are still drawn once a picture', asked > 5 && asked < 45, `${asked} times in half a second`);
  $('play').click();
  await wait(() => !playing && !now);
}

// Change a note while it plays: the new song begins with the scene that was changed.
async function theChange() {
  type(own('Night drive'));
  await ready();
  const told = await reports();
  silence();
  $('play').click();
  await wait(() => now);
  await sleep(600);
  const lateBefore = context.currentTime * 48000 - heardFrame(live);
  const version = made.version;
  const above = lights.filter((one) => !one.hidden).map((one) => one.offsetTop);
  type(`\n${own('Night drive')}`);
  await sleep(100);
  const below = lights.filter((one) => !one.hidden).map((one) => one.offsetTop);
  check('a line put in at the top takes the lights down with their lines', above.length === 3 && below.join() === above.map((top) => top + 24).join(), `${above}, then ${below}`);
  const began = performance.now();
  type(own('Night drive').replace('lead   c5 .', 'lead   eb5 .'));
  await sleep(100);
  check('the lights stay on lines that have not changed', lights.filter((one) => !one.hidden).length === 3, `${lights.filter((one) => !one.hidden).length} lights`);
  await wait(() => now && made.version !== version && now.version === made.version, 30000);
  check('a changed note is heard while it plays, from the scene it is in', now?.scene === 1 && playing, `scene ${now?.scene}, ${((performance.now() - began) / 1000).toFixed(1)} s after the key`);
  const late = context.currentTime * 48000 - heardFrame(live);
  check('after it a Stop is heard as soon as before', late - lateBefore < 4800, `${(lateBefore / 48).toFixed(0)} ms from the engine to the loudspeaker, then ${(late / 48).toFixed(0)}`);
  // Keys that follow each other fast: only the last text becomes a song.
  const many = made.version;
  for (const note of ['c5', 'd5', 'e5', 'f5']) {
    type(own('Night drive').replace('lead   c5 .', `lead   ${note} .`));
    await sleep(700);
  }
  await ready();
  check('while one goes on writing, songs that are out of date are let go', made.version - many <= 1 && made.words.includes('lead   f5 .'), `${made.version - many} songs for 4 texts`);
  $('play').click();
  type(own('Night drive').replace('lead   c5 .', 'lead   g5 .'));
  await ready();
  await sleep(400);
  check('a change after Stop does not begin to play', !playing && !now && told.at(-1).what === 2, `${told.at(-1).what}`);
}

// What is saved is what is heard.
async function theFile() {
  type(own('Toy parade'));
  await ready();
  let file;
  const real = URL.createObjectURL;
  URL.createObjectURL = (blob) => { file = blob; return 'data:,'; };
  const press = HTMLAnchorElement.prototype.click;
  let name;
  HTMLAnchorElement.prototype.click = function () { name = this.download; };
  $('save').click();
  [URL.createObjectURL, HTMLAnchorElement.prototype.click] = [real, press];
  const bytes = new Uint8Array(await file.arrayBuffer());
  const seconds = made.answer.frames / 48000;
  const { samples, lights: told, ms } = await render(48000, seconds + 0.5, [{ song: bytes, version: 1 }, { play: true, scene: null, run: 1 }]);
  const end = told.find(({ what }) => what === 2);
  check('the saved file plays from its first scene to its end', bytes[0] === 0x50 && loudest(samples) > 0.05 && end?.frame >= made.answer.frames && told.filter(({ what }) => what === 0).length === 5,
    `${name}, ${bytes.length} bytes, loudest ${loudest(samples).toFixed(2)}, over after ${(end?.frame / 48000).toFixed(1)} s`);
  results.append(`      ${seconds.toFixed(0)} s of sound in ${ms.toFixed(0)} ms, reading the file with it\n`);
}

async function checks() {
  check('a time has no sixtieth second', [0, 59.4, 59.6, 119.6].map((at) => seconds(48000 * at)).join() === '0:00,0:59,1:00,2:00', seconds(48000 * 59.6));
  await theText();
  await theTunes();
  await thePlaying();
  await theDrawing();
  await theChange();
  await theFile();
  // A fresh sound: the clock of one that has rested is less exact, and the light then comes up to 30 ms after the sound.
  letGo();
  type(TICKS);
  await ready();
  const step = () => {
    const one = lights[0];
    return one.hidden ? -1 : made.answer.scenes[0].parts[0].steps.findIndex(([, column]) => Math.abs(placeOf(3, column, 1).left - one.offsetLeft) < 1);
  };
  await lightAndSound(4, 6, step, () => sleep(7000));
  type(own('Night drive'));
  await ready();
  await stopWhileItStarts();
  await wait(() => !playing);
}

function restore() {
  if (playing) $('play').click();
  for (const one of tunes) one.now = undefined;
  choose(tunes[0]);
}
