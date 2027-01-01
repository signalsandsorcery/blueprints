// The pedalboard's own checks.

const RATE = 48000;
const [SQUEEZE, DRIVE, TONE, ECHO] = [0, 1, 2, 3];

// A tone of 110 hertz as a WAV file of 32-bit floats, one channel. It goes on without a join.
function toneFile(title, seconds) {
  const samples = Float32Array.from({ length: seconds * RATE }, (_, n) => 0.15 * Math.sin((2 * Math.PI * 110 * n) / RATE));
  const header = new DataView(new ArrayBuffer(44));
  const word = (at, letters) => [...letters].forEach((letter, n) => header.setUint8(at + n, letter.charCodeAt(0)));
  word(0, 'RIFF');
  header.setUint32(4, 36 + 4 * samples.length, true);
  word(8, 'WAVEfmt ');
  header.setUint32(16, 16, true);
  header.setUint16(20, 3, true); // floats
  header.setUint16(22, 1, true); // one channel
  header.setUint32(24, RATE, true);
  header.setUint32(28, 4 * RATE, true);
  header.setUint16(32, 4, true);
  header.setUint16(34, 32, true);
  word(36, 'data');
  header.setUint32(40, 4 * samples.length, true);
  return new File([header, samples], title);
}

// What the page sends an engine: the board, the open sound and Play.
function messagesFor(arrange) {
  const messages = [{ set: allSettings(), arrange }];
  hand({ node: { port: { postMessage: (message) => messages.push(message) } } });
  return [...messages, { play: true }];
}

const largestStep = (x) => x.reduce((most, now, n) => (n ? Math.max(most, Math.abs(now - x[n - 1])) : 0), 0);
const loudness = (x) => Math.sqrt(x.reduce((sum, y) => sum + y * y, 0) / x.length);

// Keeps the largest step between two samples, and says it when it is asked.
const WATCH = `registerProcessor('watch', class extends AudioWorkletProcessor {
  constructor() {
    super();
    [this.last, this.most, this.loudest] = [0, 0, 0];
    this.port.onmessage = () => {
      this.port.postMessage([this.most, this.loudest]);
      [this.most, this.loudest] = [0, 0];
    };
  }
  process([[input]]) {
    for (const x of input ?? []) {
      this.most = Math.max(this.most, Math.abs(x - this.last));
      this.loudest = Math.max(this.loudest, Math.abs(x));
      this.last = x;
    }
    return true;
  }
});`;

function touch(kind, target, x, y) {
  target.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: 1, pointerType: 'mouse', clientX: x, clientY: y }));
}
const middle = (element) => {
  const box = element.getBoundingClientRect();
  return [box.left + box.width / 2, box.top + box.height / 2];
};
const shownOrder = () => [...$('board').children].map((box) => +box.dataset.pedal).join(' ');

async function theOrder() {
  startOver();
  takeDemo(2);
  const after = await render(RATE, 10, messagesFor([SQUEEZE, DRIVE, TONE, ECHO]));
  const before = await render(RATE, 10, messagesFor([SQUEEZE, ECHO, DRIVE, TONE]));
  const apart = loudness(after.samples.map((x, n) => x - before.samples[n])) / loudness(after.samples);
  check('the echo before the drive is another sound than after it', apart > 0.1, `the difference is ${(100 * apart).toFixed(0)} % of the sound`);
  check('four pedals are far faster than they need to be', after.ms < 3000, `10 s took ${after.ms.toFixed(0)} ms, ${(after.ms / 100).toFixed(2)} % of one core`);
}

// Save gives the sound once through the board as it stands, and the echo rings out.
async function theFile() {
  startOver();
  takeDemo(2);
  // In the file the cables are in before the sound begins. In the engine that plays they fade in with its first notes, and the
  // echo and the squeeze remember those. So they are off here. The test in web/src/lib.rs has all four on.
  flip(SQUEEZE);
  flip(ECHO);
  const [left, right] = await wavSamples(await wavFile(32));
  check('the file is the sound once, and two seconds more', left.length === frames + 2 * rate && right.length === left.length, `${left.length} frames`);
  const { samples } = await render(rate, frames / rate, messagesFor(order));
  const apart = (late) => {
    let most = 0;
    for (let n = rate; n < frames - 128; n++) most = Math.max(most, Math.abs(left[n] - samples[n + late]));
    return most;
  };
  check('after the first second it is what is heard, sample for sample', apart(0) === 0, `${apart(0)} off`);
  check('one frame late would be noticed', apart(1) > 0.01, `${apart(1).toFixed(3)} off`);
  flip(ECHO);
  echoGoes(true);
  const [echoes] = await wavSamples(await wavFile(32));
  const [early, end] = [echoes.subarray(frames + rate / 20, frames + rate / 2), echoes.subarray(-rate / 20)].map(loudness);
  check('the echo rings out', early > 1e-3 && end < 0.3 * early, `${early.toFixed(4)} after the sound, ${end.toFixed(4)} at the end`);
  const { name: called } = await pressSave();
  check('its name says what it is', called === 'Lead with pedals.wav', called);
  startOver();
}

async function movingWhileItSounds() {
  await openFile(toneFile('tone.wav', 1));
  // What the tone's own steps are, in every order in which the pedals can stand.
  const orders = [[]];
  for (let n = 0; n < 4; n++) {
    orders.push(...orders.splice(0).flatMap((some) => [0, 1, 2, 3].filter((one) => !some.includes(one)).map((one) => [...some, one])));
  }
  let own = 0;
  for (const one of orders) {
    const { samples } = await render(RATE, 1.5, messagesFor(one));
    own = Math.max(own, largestStep(samples.subarray(RATE)));
  }

  const { context: running, node } = await open();
  await running.audioWorklet.addModule(`data:text/javascript,${encodeURIComponent(WATCH)}`);
  const watch = new AudioWorkletNode(running, 'watch');
  node.connect(watch).connect(running.destination);
  const measured = () => new Promise((done) => {
    watch.port.onmessage = ({ data }) => done(data);
    watch.port.postMessage(0);
  });
  await press();
  await sleep(1000);
  await measured();
  for (let n = 0; n < 40; n++) {
    // One step at a time by the arrows, and the echo from one end to the other by its button.
    if (n % 3) [...$('board').querySelectorAll('.move:enabled')][n % 6].click();
    else $(n % 2 ? 'after' : 'before').click();
    await sleep(30 + 35 * (n % 4));
  }
  const [step1, loudest] = await measured();
  // While a pedal fades in, the squeeze settles, so the steps grow a little. A cable cut without a fade makes one as large
  // as the sound itself. The device may run at another rate, and then its steps are larger or smaller.
  const limit = 3 * own * Math.max(1, RATE / running.sampleRate);
  check('forty moves while a tone sounds, and no click', step1 <= limit && loudest > 0.05, `the largest step is ${step1.toFixed(4)}, in standing orders ${own.toFixed(4)}, and a cut would be up to ${loudest.toFixed(2)}`);

  node.disconnect(watch);
  await press();
  await sleep(200);
}

async function byHand() {
  startOver();
  const grips = pedals.map((_, pedal) => boxes[pedal].box.querySelector('h3'));
  grips.forEach((grip) => { grip.setPointerCapture = () => {}; }); // A made-up pointer cannot be captured.
  $('board').scrollIntoView({ block: 'center' });
  const [from, to] = [middle(grips[ECHO]), middle(grips[SQUEEZE])];
  touch('pointerdown', grips[ECHO], ...from);
  for (let n = 1; n <= 8; n++) {
    touch('pointermove', grips[ECHO], ...from.map((x, side) => x + ((to[side] - x) * n) / 8 - (n === 8 ? 12 : 0)));
    await sleep(20);
  }
  const box = boxes[ECHO].box.getBoundingClientRect();
  const under = box.left < to[0] && box.right > to[0] - 12;
  touch('pointerup', grips[ECHO], ...to);
  check('a pedal can be dragged to the front, and stays under the finger', shownOrder() === '3 0 1 2' && order.join(' ') === '3 0 1 2' && under, shownOrder());

  const { later } = boxes[ECHO];
  later.focus();
  later.click();
  check('an arrow moves it one place, and keeps the focus', shownOrder() === '0 3 1 2' && document.activeElement === later, shownOrder());
  document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: '2' }));
  check('the key 2 switches the second pedal off', settings[ECHO][0] === 0 && boxes[ECHO].foot.ariaPressed === 'false', boxes[ECHO].foot.textContent);

  setDial(`p${ECHO}k1`, 300);
  const kept = JSON.stringify([order, settings]);
  await sleep(50);
  startOver();
  const fresh = JSON.stringify([order, settings]) !== kept;
  store.set('board', JSON.stringify({ order: JSON.parse(kept)[0], settings: JSON.parse(kept)[1] }));
  recall();
  check('the board is there again when you come back', fresh && JSON.stringify([order, settings]) === kept, `${order.join(' ')}, echo ${settings[ECHO][1]} ms`);
  store.set('board', '{"order":[9]}');
  recall();
  check('and a damaged memory changes nothing', JSON.stringify([order, settings]) === kept, 'as before');

  await openFile(new File(['ID3 not a sound this app reads'], 'song.mp3'));
  check('a file it cannot read is refused, and the sound stays', $('status').textContent.includes('song.mp3: not a WAV or AIFF file') && name === 'tone.wav', $('status').textContent);
  const huge = hugeFile('huge.wav');
  await openFile(huge);
  checkHuge(huge, $('status').textContent);
  await checkDropped();
  startOver();
  takeDemo(2);
}

// Start over does not cost anybody their board, and each change can be taken back.
async function undone() {
  startOver();
  before = [];
  const seen = () => `${shownOrder()} | ${[...$('board').children].map((box) => [...box.querySelectorAll('output')].map((one) => one.textContent).join(' ') + box.querySelector('.foot').textContent).join(' | ')}`;
  const heard = async () => (await render(RATE, 3, messagesFor(order))).samples;
  const same = (a, b) => a.every((x, n) => x === b[n]);
  $('before').click();
  setDial(`p${DRIVE}k1`, 10);
  boxes[SQUEEZE].foot.click();
  const [own, ownHeard] = [seen(), await heard()];
  $('again').click();
  const [there, thereHeard, said] = [seen(), await heard(), $('status').textContent];
  $('undo').click();
  const [back, backHeard] = [seen(), await heard()];
  check('Undo after Start over brings the board back', there !== own && back === own && said !== '' && !same(ownHeard, thereHeard) && same(ownHeard, backHeard),
    `the page is ${back === own ? 'the same' : `${back} and was ${own}`}, the sound ${same(ownHeard, backHeard) ? 'the same' : 'another one'}; it said: ${said}`);

  before = [];
  const states = [seen()];
  for (const edit of [
    () => { for (const ms of [200, 250, 320]) setDial(`p${ECHO}k1`, ms); $(`p${ECHO}k1`).dispatchEvent(new Event('change')); },
    () => { setDial(`p${ECHO}k1`, 400); $(`p${ECHO}k1`).dispatchEvent(new Event('change')); },
    () => setDial(`p${ECHO}k2`, 70),
    () => boxes[TONE].foot.click(),
    () => boxes[SQUEEZE].later.click(),
    () => $('after').click(),
    () => $('again').click(),
  ]) {
    edit();
    states.push(seen());
  }
  const many = states.length - 1;
  states.pop();
  let right = 0;
  while (states.length && !$('undo').disabled) {
    $('undo').click();
    if (seen() === states.pop()) right += 1;
  }
  check('and takes back knobs, switches and places one by one', right === many && !states.length && $('undo').disabled, `${right} of ${many} changes`);
  startOver();
}

const wasBoard = store.get('board');
const wasVolume = $('volume').value;
async function checks() {
  $('volume').value = 0;
  setLevel();
  await theOrder();
  await theFile();
  await movingWhileItSounds();
  await byHand();
  await undone();
  await stopWhileItStarts();
}

function restore() {
  if (wasBoard) store.set('board', wasBoard);
  recall();
  showAll();
  before = [];
  keep(boardNow());
  $('volume').value = wasVolume;
  setLevel();
}
