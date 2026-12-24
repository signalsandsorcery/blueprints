// The engine's module is used twice: by the browser's audio thread, and here, to put what was measured into words.
const { instance: { exports: paper } } = await WebAssembly.instantiate(wasm);

const SECONDS = paper.seconds();
const now = () => performance.now() / 1000;
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

// What the shared part asks a page for. There is no volume: the tone is always equally soft.
const first = () => [];
const level = () => 1;
const showPlaying = () => {};
const say = (message) => { $('status').textContent = message; };

// ───────────────────────── measuring ─────────────────────────

let reports = []; // what the audio thread has counted, ten times a second
let clocks = []; // { at, ahead }: how far the sound's clock is ahead of the page's, in seconds
let hiddenSince;
let hidden = 0;
let run = 0; // counts the checks, so that one that was stopped ends
let stopped; // the last one that was

// The shared part calls this when a report is heard.
function light(step, report) {
  if (report?.period) reports.push(report);
}

document.addEventListener('visibilitychange', () => {
  if (document.hidden) hiddenSince = now();
  else if (hiddenSince !== undefined) {
    hidden += now() - hiddenSince;
    hiddenSince = undefined;
  }
});

function readClock() {
  if (live) clocks.push({ at: now(), ahead: live.context.currentTime - now() });
}

// How far the sound's clock fell behind the page's, in milliseconds. A page can only read it late, never early, so the
// furthest ahead of each second is right.
function behind() {
  if (clocks.length < 2) return NaN;
  const most = (some) => Math.max(...some.map(({ ahead }) => ahead));
  const [began, ended] = [clocks[0].at, clocks.at(-1).at];
  return 1000 * (most(clocks.filter(({ at }) => at < began + 1)) - most(clocks.filter(({ at }) => at > ended - 1)));
}

// The gaps that the browser counts itself. Only some browsers do.
function countedGaps(context) {
  const stats = context.playbackStats ?? context.playoutStats;
  return stats?.underrunEvents ?? stats?.fallbackFramesEvents ?? NaN;
}

async function measure() {
  const mine = ++run;
  const going = () => mine === run;
  reports = [];
  clocks = [];
  say('');
  show('during');
  $('left').textContent = SECONDS;
  $('live').textContent = 'Listening to the device';
  let running;
  try {
    running = await open(); // still inside the press, which is when a browser allows sound
  } catch {
    return show('before'); // The shared part has said why.
  }
  if (!going()) {
    if (stopped === run && live === running) letGo(); // Stop was pressed while the sound was starting
    return;
  }
  const { context } = running;
  setPlaying(true);
  requestAnimationFrame(follow);
  send({ tone: !$('silent').checked, count: true });
  // For a second the engine learns how many frames the device takes at a time.
  for (const since = now(); going() && !reports.length && now() - since < 8;) await pause(50);
  if (!going()) return;
  if (!reports.length) {
    close();
    say('The browser did not start the sound. Look whether another app is using it, and check again.');
    return show('before');
  }
  const [startReport, startGaps, began] = [reports.at(-1), countedGaps(context), now()];
  hidden = 0;
  if (document.hidden) hiddenSince = began;
  let moved = began; // when the sound's clock last went on
  let stuckAt = context.currentTime;
  while (going() && now() - began < SECONDS) {
    readClock();
    showLive(began, startReport);
    if (context.currentTime !== stuckAt) [stuckAt, moved] = [context.currentTime, now()];
    // The browser took the sound away: another app, a call, a locked phone.
    if (live !== running || now() - moved > 2) break;
    await pause(100);
  }
  if (!going()) return;
  const seconds = now() - began;
  if (hiddenSince !== undefined) hidden += now() - hiddenSince;
  hiddenSince = document.hidden ? now() : undefined;
  const last = reports.at(-1);
  const away = context.outputLatency > 0; // whether the browser tells the device's own delay
  const base = context.baseLatency > 0 ? context.baseLatency : 0;
  const complete = seconds >= SECONDS && live === running;
  const size = paper.words(
    complete ? seconds : moved - began, complete, context.sampleRate, last.period,
    away || base ? 1000 * (base + (away ? context.outputLatency : 0)) : NaN, away,
    last.calls - startReport.calls, last.late - startReport.late, countedGaps(context) - startGaps,
    complete ? behind() : NaN, hidden,
  );
  showResult(new TextDecoder().decode(new Uint8Array(paper.memory.buffer, paper.text(), size)));
  close();
}

// Let the tone fade out, and give the sound back.
async function close() {
  if (!live) return;
  const was = live;
  send({ tone: false, count: false });
  setPlaying(false);
  await pause(600);
  if (live === was && !playing) letGo();
}

function stop() {
  stopped = run += 1;
  close();
  show('before');
}

// The browser's name goes into the result, as it calls itself.
{
  const name = new TextEncoder().encode(navigator.userAgent).slice(0, 1000);
  // The address first: asking for it can move the memory.
  const room = paper.system_room(name.length);
  new Uint8Array(paper.memory.buffer, room, name.length).set(name);
}

// ───────────────────────── showing ─────────────────────────

function show(part) {
  for (const id of ['before', 'during', 'after']) $(id).hidden = id !== part;
  if (part !== 'after') {
    $('lead').textContent = 'How steady is the audio of this device?';
    $('lead').className = 'lead';
  }
}

function showLive(began, start) {
  $('left').textContent = Math.max(0, Math.ceil(SECONDS - (now() - began)));
  const last = reports.at(-1);
  const late = last.late - start.late;
  $('live').textContent = `${last.calls - start.calls} calls of the audio thread, ${late || 'none'} late`;
  draw(start);
}

// One line for each tenth of a second. A tall one is a tenth of a second with a late call in it.
function draw(start) {
  const canvas = $('canvas');
  const scale = devicePixelRatio || 1;
  [canvas.width, canvas.height] = [canvas.clientWidth * scale, canvas.clientHeight * scale].map(Math.round);
  const context = canvas.getContext('2d');
  const seen = reports.slice(reports.indexOf(start));
  const each = canvas.width / (SECONDS * 10);
  seen.forEach((report, n) => {
    const late = n > 0 && report.late > seen[n - 1].late;
    const tall = canvas.height * (late ? 0.9 : 0.25);
    context.fillStyle = late ? '#ffb765' : '#8fa3b8';
    context.fillRect(n * each, (canvas.height - tall) / 2, Math.max(1, each * 0.6), tall);
  });
}

function showResult(words) {
  const [figures, text] = words.split('\n\n');
  const [sentence, ...lines] = figures.split('\n');
  show('after');
  $('lead').textContent = sentence;
  $('lead').className = `lead ${sentence.startsWith('Steady') ? 'good' : /^No(thing| gap)/.test(sentence) ? '' : 'bad'}`;
  $('figures').replaceChildren(...lines.flatMap((line) => {
    const [name, value] = line.split('\t');
    const [dt, dd] = [document.createElement('dt'), document.createElement('dd')];
    [dt.textContent, dd.textContent] = [name, value];
    if (value === 'not measured') dd.className = 'unknown';
    return [dt, dd];
  }));
  $('note').textContent = hidden > 0
    ? 'The page was hidden for a while. A browser may then slow it down, so check again with the page in view.'
    : figures.includes('not measured') ? 'Where it says "not measured", this browser does not tell.' : '';
  $('text').value = text;
}

async function copy() {
  try {
    await navigator.clipboard.writeText($('text').value);
    $('copy').textContent = 'Copied';
  } catch {
    // A page from a file may not write to the clipboard in every browser.
    $('text').select();
    $('copy').textContent = 'Selected: copy it now';
  }
  setTimeout(() => { $('copy').textContent = 'Copy the result'; }, 2500);
}

const warn = () => {
  $('warning').textContent = $('silent').checked
    ? `It takes ${SECONDS} seconds, and you will hear nothing.`
    : `You will hear a quiet tone for ${SECONDS} seconds, ${paper.softer()} dB below full level: far softer than a song. With headphones on, turn the volume down first.`;
};

$('play').onclick = measure;
$('again').onclick = measure;
$('stop').onclick = stop;
$('copy').onclick = copy;
$('silent').onchange = warn;
document.addEventListener('keydown', ({ key }) => { if (key === 'Escape' && !$('during').hidden) stop(); });
warn();
