// ───────────────────────── test.html only ─────────────────────────
//
// The page's own proof, in any browser: open test.html and press the button. It works the real controls and reads what the page
// says. That the reader is right about every kind of damage is proven in Rust, with Runepact's conformance kit.

const results = element('pre', { id: 'results', style: 'margin: 24px auto; white-space: pre-wrap; font: 13px/1.5 ui-monospace, monospace' });
const start = element('button', { id: 'run', textContent: 'Run the checks', style: 'padding: 10px 20px; margin: 20px; border: 1px solid; border-radius: 8px' });
document.body.append(start, results);

let failures = 0;
function check(name, good, measured) {
  if (!good) failures += 1;
  results.append(`${good ? 'PASS' : 'FAIL'}  ${name}: ${measured}\n`);
}
const said = () => $('verdict').innerText;
const settled = async () => { do await new Promise((next) => setTimeout(next, 20)); while (!$('verdict').dataset.kind); };
async function drop(...files) {
  const data = new DataTransfer();
  for (const file of files) data.items.add(file);
  $('verdict').dataset.kind = '';
  dispatchEvent(new DragEvent('drop', { dataTransfer: data, cancelable: true }));
  await settled();
}
async function pressed(id) {
  $('verdict').dataset.kind = '';
  $(id).click();
  await settled();
}
// A wave, and not the one flat line that a sound without any wave gets: ink in more rows than a line has.
function drawn(canvas) {
  if (!canvas.width || !canvas.height) return false;
  const { data, width, height } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);
  let rows = 0;
  for (let y = 0; y < height; y++) rows += data.subarray(4 * y * width, 4 * (y + 1) * width).some((x) => x) ? 1 : 0;
  return rows > 4 * (devicePixelRatio || 1);
}

async function checks() {
  checkOutline();
  const song = bytesOf('song-file');
  await drop(new File([song], 'mine.sasplay'));
  const rows = [...$('scenes').tBodies[0].rows].map((row) => [...row.cells].map((cell) => cell.innerText.replace(/\s+/g, ' ')));
  check('a dropped song is whole', $('verdict').dataset.kind === 'good' && !$('song').hidden, said().replace(/\s+/g, ' '));
  check('with its two scenes, their lengths and tempo', rows.length === 2 && rows.every((row) => row[1].startsWith('0:08.0') && row[2] === '120 bpm' && / dB$/.test(row[3])), JSON.stringify(rows));
  check('and six transitions, of which three are heard', document.querySelectorAll('#joins td:not(.none)').length === 6 && document.querySelectorAll('#joins .heard').length === 3, `${document.querySelectorAll('#joins .heard').length} heard`);
  await new Promise((next) => setTimeout(next, 500));
  const waves = [...document.querySelectorAll('.route canvas')];
  check('every scene of the order is drawn', waves.length === 2 && waves.every(drawn), `${waves.length} waves`);
  check('the report has it all', ['mine.sasplay', 'Whole', 'Loop A', 'Loop B to silence'].every((word) => report.includes(word)), `${report.length} letters`);

  // WebKit ends the text of blocks with a new line, and Chrome does not.
  const named = () => $('missing').innerText.trim();
  check('nothing is missing in it', !named() && !report.includes('Missing'), `"${named()}"`);
  const whole = await reader.open(song);
  show('one way less.sasplay', 1, { ...whole, joins: whole.joins.filter(({ from, to }) => from !== 1 || to !== 0), missing: [[1, 0]] });
  check('a way without a transition is named', named() === 'Missing: Loop B to Loop A. A listener cannot go that way.' && report.endsWith(named()) && document.querySelectorAll('#joins td:not(.none)').length === 5, named());
  show('no way.sasplay', 1, { ...whole, missing: Array(11).fill([1, null]) });
  check('of many the first eight are named, and the others counted', named().split('\n').length === 9 && named().endsWith('Missing: 3 more'), named().split('\n').at(-1));

  await pressed('damaged');
  check('one changed bit is found, and said in a sentence', $('verdict').dataset.kind === 'bad' && /will not play\s.*has changed/s.test(said()) && $('song').hidden, said().replace(/\s+/g, ' '));
  check('without a code, which is in the report', !/[A-Z]_[A-Z]/.test(said()) && /[A-Z]_[A-Z]/.test(report), report.split('\n').at(-1));
  await drop(new File([song.subarray(0, 5000)], 'half.sasplay'));
  check('half a download is damaged', $('verdict').dataset.kind === 'bad' && !$('verdict').innerText.includes('undefined'), said().replace(/\s+/g, ' '));
  await drop(new File([], 'empty.sasplay'));
  check('an empty file is empty', /is empty/.test(said()), said().replace(/\s+/g, ' '));
  await drop(new File(['RIFF....WAVE'], 'song.wav'));
  check('a file of another kind is no song', /not a song/.test(said()), said().replace(/\s+/g, ' '));

  const huge = hugeFile('huge.sasplay');
  await take(huge);
  checkHuge(huge, `${said()} ${report}`.replace(/\s+/g, ' '));
  checkDragged(() => $('drop').classList.contains('over'));

  // Two at once: the page shows the last one.
  inspect('slow.sasplay', song);
  await inspect('last.sasplay', new Uint8Array());
  await new Promise((next) => setTimeout(next, 1500));
  check('of two songs the last one stays', /is empty/.test(said()) && $('song').hidden, said().replace(/\s+/g, ' '));
  await pressed('example');
  check('and the page goes on', $('verdict').dataset.kind === 'good' && !$('song').hidden, said().replace(/\s+/g, ' '));
}

start.onclick = async () => {
  start.disabled = true;
  try { await checks(); } catch (error) { check('the checks ran', false, error.stack ?? error); }
  results.append(failures ? `${failures} FAILED` : 'ALL PASSED');
};
