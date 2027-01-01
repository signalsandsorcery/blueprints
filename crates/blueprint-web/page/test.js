// ───────────────────────── test.html only ─────────────────────────
//
// The page's own proof, in any browser: open test.html and press the button. Every blueprint's test.js begins with this
// and has checks(), which runs its own, and restore(), which puts the page back.
//
// It works the real controls, then measures what the worklet put out. Nothing is judged by ear, and the loudspeaker stays
// silent.

function element(tag, id, style, ...children) {
  const made = document.createElement(tag);
  Object.assign(made, { id });
  made.style = style;
  made.append(...children);
  return made;
}

const results = element('pre', 'results', 'margin: 24px auto; white-space: pre-wrap; font: 13px/1.5 ui-monospace, monospace');
const start = element('button', 'run', 'padding: 10px 20px; margin: 20px; border: 1px solid; border-radius: 8px', 'Run the checks');
document.body.append(start, results);

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
let failures = 0;
function check(name, good, measured) {
  if (!good) failures += 1;
  results.append(`${good ? 'PASS' : 'FAIL'}  ${name}: ${measured}\n`);
}

function setDial(id, value) {
  $(id).value = value;
  $(id).dispatchEvent(new Event('input'));
}

// Render `seconds` with no loudspeaker. Returns the left channel, the light's messages and how long the work took in ms.
async function render(rate, seconds, messages) {
  const offline = new OfflineAudioContext(2, Math.ceil(rate * seconds), rate);
  const node = await engineIn(offline, messages);
  const lights = [];
  // A browser may render before the worklet is there, and then the first blocks are silent. So stand at the first
  // frame until it has answered the messages it begins with.
  const answered = new Promise((done) => {
    node.port.onmessage = ({ data }) => {
      if (data.frame !== undefined) lights.push(data);
      done(true);
    };
    setTimeout(done, 2000, false);
  });
  // Some browsers make the worklet only once the rendering has begun. Those that cannot stand still have made it before.
  // Chrome 159 does not make it while it stands still: no answer comes, and that wait is no work.
  let idle = 0;
  const stand = async () => {
    const from = performance.now();
    if (!await answered) idle = performance.now() - from;
    offline.resume();
  };
  if (offline.suspend) offline.suspend(0).then(stand);
  else await answered;
  node.connect(offline.destination);
  const began = performance.now();
  const buffer = await offline.startRendering();
  const ms = performance.now() - began - idle;
  await sleep(50); // the last messages
  return { samples: buffer.getChannelData(0), lights, ms };
}

// The largest difference between what was rendered and each hit's own sound, `one`, pasted at its frame.
function difference(samples, hits) {
  const rest = Float32Array.from(samples);
  for (const { one, frame } of hits) {
    for (let i = 0; i < one.length && frame + i < rest.length; i++) rest[frame + i] -= one[i];
  }
  return rest.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
}

// How much sound has been heard, in seconds, by the clock that a page goes by. It can differ from the page's own
// time. What a page shows is right if it follows the sound, so a check of that goes by this too. soundRate() gives the end of
// a sentence for the log when the two are not the same.
const soundTime = () => heardFrame(live) / live.context.sampleRate;
function soundRate() {
  const [sound, clock] = [soundTime(), performance.now()];
  return () => {
    const rate = (soundTime() - sound) / ((performance.now() - clock) / 1000);
    return Math.abs(rate - 1) < 0.03 ? '' : `; here ${rate.toFixed(2)} seconds of sound are heard in a second`;
  };
}

// Notes the context's frame of every sound that follows 5 ms of silence.
const EARS = `registerProcessor('ears', class extends AudioWorkletProcessor {
  silent = 1e9;
  process([[input]]) {
    if (input) for (let i = 0; i < input.length; i++) {
      if (input[i] === 0) this.silent++;
      else { if (this.silent > sampleRate / 200) this.port.postMessage(currentFrame + i); this.silent = 0; }
    }
    return true;
  }
});`;

// Plays the page, muted, and compares its light with the sounds the engine made. The page must be set so that every one
// of its `steps` steps makes one sound, with silence before the next. `litStep()` reads the light from the document, and
// `play()` lets some seconds pass, with changes if it likes, in which at least
// `least` steps are heard.
async function lightAndSound(steps, least, litStep, play) {
  // A context at its start, as a browser shows it for some pictures: it counts, and knows nothing of its loudspeaker yet.
  const kept = readings;
  readings = [];
  const starting = { currentTime: 0.7, sampleRate: 48000, outputLatency: 0, baseLatency: 0.005, getOutputTimestamp: () => ({ contextTime: 0, performanceTime: 0 }) };
  const early = heardFrame({ context: starting });
  const late = heardFrame({ context: { ...starting, currentTime: 4 } });
  readings = kept;
  check('no light before the browser knows its loudspeaker, unless it never does', early < 0 && late > 0, `frame ${early}, and after four seconds ${late.toFixed(0)}`);

  const { context, node, volume } = await open();
  // This leaves the engine unconnected for a moment, which must not shift the light.
  volume.disconnect();
  await context.audioWorklet.addModule(`data:text/javascript,${encodeURIComponent(EARS)}`);
  const ears = new AudioWorkletNode(context, 'ears');
  const onsets = [];
  ears.port.onmessage = ({ data }) => onsets.push(data);
  node.connect(ears).connect(context.destination);

  const seen = [];
  let looking = true;
  (function look() {
    if (!looking) return;
    // The time of this picture and what the browser says of the loudspeaker, and then, when the page has drawn, its light.
    requestAnimationFrame(() => {
      const picture = { now: performance.now(), clock: clockReading(live) };
      setTimeout(() => {
        seen.push({ ...picture, step: litStep() });
        look();
      });
    });
  }());

  $('play').click();
  await play();
  looking = false;
  $('play').click();
  await sleep(400);
  node.disconnect(ears);
  volume.connect(context.destination);

  // The two clocks run at one speed, so the middle of all the readings is what was heard when. The page cannot know
  // that while it plays, and this does not use the page's estimate.
  const clocks = seen.map((s) => s.clock).filter((one) => one !== undefined).sort((a, b) => a - b);
  const clock = clocks[clocks.length >> 1];
  for (const s of seen) s.heard = (clock + s.now / 1000) * context.sampleRate;
  // The nth sound is step n. The limit: behind by at most the time between two pictures, because a page can change only
  // then, and 10 ms for the page's careful reading of the clock. Ahead by at most 6 ms, a third of a picture: just after its
  // start a browser can leave out what its device takes at once, 256 frames here, and the sound is later by that than the
  // engine has said.
  const picture = seen.length > 1 ? (seen.at(-1).heard - seen[0].heard) / (seen.length - 1) : 0;
  const ms = (frames) => (frames * 1000) / context.sampleRate;
  let wrong = 0;
  let behind = 0;
  let ahead = 0;
  const moved = new Set();
  for (const { heard, step } of seen) {
    const at = onsets.findLastIndex((frame) => frame <= heard);
    if (at < 0 ? step === -1 : step === at % steps) {
      if (at >= 0 && !moved.has(at)) { moved.add(at); behind = Math.max(behind, heard - onsets[at]); }
    } else if (at >= 0 && step === (at ? (at - 1) % steps : -1) && ms(heard - onsets[at]) <= ms(picture) + 10) {
      behind = Math.max(behind, heard - onsets[at]);
    } else if (step === (at + 1) % steps && ms(onsets[at + 1] - heard) <= 6) {
      ahead = Math.max(ahead, onsets[at + 1] - heard);
    } else {
      wrong += 1;
      const off = [heard - onsets[at], heard - onsets[at + 1]].map((f) => ms(f).toFixed(1));
      results.append(`      wrong: step ${step + 1} lit ${off[0]} ms after sound ${at} and ${off[1]} ms after the next\n`);
    }
  }
  check('the light is on the step that is heard', wrong === 0 && moved.size >= least && ms(behind) <= ms(picture) + 10,
    `${seen.length} pictures, ${moved.size} steps, ${wrong} wrong; the light is at most ${ms(behind).toFixed(0)} ms behind the sound and ${ms(ahead).toFixed(0)} ms ahead, a picture is ${ms(picture).toFixed(0)} ms`);
  const reported = (context.outputLatency ?? 0) * 1000;
  results.append(`      the browser reports ${reported.toFixed(0)} ms from the engine to the loudspeaker\n`);
}

// Another tab comes to the front while `work` runs: after its hide() the page is hidden, and all the while it gets no
// pictures.
async function inAnotherTab(work) {
  const picture = window.requestAnimationFrame;
  const waiting = [];
  const turned = () => document.dispatchEvent(new Event('visibilitychange'));
  window.requestAnimationFrame = (draw) => waiting.push(draw);
  try {
    await work(() => {
      Object.defineProperty(document, 'hidden', { configurable: true, value: true });
      turned();
    });
  } finally {
    delete document.hidden;
    window.requestAnimationFrame = picture;
    turned();
    for (const draw of waiting) requestAnimationFrame(draw);
  }
}

// The browser stops the sound while somebody looks at the page. It comes back when it is asked for. Where it does not, the page says so
// as long as that lasts.
async function heldBackAndBack() {
  if (!playing) $('play').click();
  const { context: mine } = await open();
  const until = async (what) => { for (let n = 0; n < 150 && !what(); n++) await new Promise((done) => setTimeout(done, 20)); return what(); };
  await until(() => mine.state === 'running' && mine.currentTime > 0.2);
  await mine.suspend();
  check('a sound that the browser stopped is asked for again', await until(() => mine.state === 'running') && playing, mine.state);
  mine.resume = async () => {};
  await mine.suspend();
  const told = await until(() => /holds the sound back/.test($('status').textContent));
  check('and if it does not come, the page says why nothing is heard', told && live?.context === mine, $('status').textContent);
  delete mine.resume;
  await mine.resume();
  check('it goes on where it was, and the words go', await until(() => mine.state === 'running' && !/holds the sound/.test($('status').textContent)) && live.context === mine, mine.state);
  $('play').click();
}

// `change()` changes something just before the page is hidden, and `is(message)` says whether a message tells of it.
async function aChangeBeforeHiding(change, is) {
  const { node: { port } } = await open();
  const sent = [];
  port.postMessage = (...message) => {
    sent.push(message[0]);
    MessagePort.prototype.postMessage.apply(port, message);
  };
  let told;
  await inAnotherTab((hide) => {
    change();
    hide();
    told = sent.some(is);
  });
  delete port.postMessage;
  check('a change made just before another tab comes to the front is heard', told, `${sent.length} messages`);
}

// Play and then Stop while the sound is still starting. Between two messages of a page the engine can render, and here it
// always does: each message waits 25 ms after the one before. What is listened to is the engine, or `behind` the volume, for
// a page whose Stop is there.
async function stopWhileItStarts(play = () => $('play').click(), stop = play, behind = false) {
  const real = engineIn;
  let ear;
  let loaded;
  let told; // what the engine was sent, by name. `tend` comes by the clock and says nothing of a press
  engineIn = async (sound, messages) => {
    const node = await real(sound, messages);
    ear = new AnalyserNode(sound, { fftSize: 32768 });
    node.connect(ear).connect(new GainNode(sound, { gain: 0 })).connect(sound.destination);
    let before = Promise.resolve();
    told = [];
    node.port.postMessage = (...message) => {
      if (!message[0].tend) told.push(Object.keys(message[0]).join());
      // One after the other, because two timers may end in the wrong order.
      before = before.then(async () => {
        if (!message[1]?.length) await sleep(25);
        MessagePort.prototype.postMessage.apply(node.port, message);
      });
    };
    loaded?.();
    return node;
  };
  const listen = async () => {
    const { node, volume } = await open();
    volume.disconnect();
    if (!behind) return;
    node.disconnect(ear);
    volume.connect(ear);
  };
  const wave = new Float32Array(32768);
  const loudest = async (ms, enough = Infinity) => {
    let most = 0;
    for (const end = performance.now() + ms; performance.now() < end && most < enough; await sleep(50)) {
      ear.getFloatTimeDomainData(wave);
      most = wave.reduce((so, x) => Math.max(so, Math.abs(x)), most);
    }
    return most;
  };
  const found = [];
  for (const when of ['at once', 'when the engine is loaded']) {
    if (live) letGo();
    loaded = when === 'at once' ? undefined : stop;
    play();
    if (!loaded) stop();
    await listen();
    found.push({ when, level: await loudest(1000), playing });
  }
  check('Stop while the sound still starts: nothing is heard', found.every((one) => one.level === 0 && !one.playing),
    found.map((one) => `${one.when}: level ${one.level.toFixed(4)}${one.playing ? ', and it plays' : ''}`).join('; '));
  loaded = undefined;
  const heard = async (...presses) => {
    if (live) letGo();
    for (const press of presses) press();
    await listen();
    const level = await loudest(6000, 0.001);
    const all = [...told];
    stop();
    return { level, all };
  };
  const one = await heard(play);
  check('and without the Stop it is heard', one.level >= 0.001, `level ${one.level.toFixed(4)}`);
  const three = await heard(play, stop, play);
  check('Play, Stop and Play while it starts is one Play', three.level >= 0.001 && three.all.join(' ') === one.all.join(' '),
    `level ${three.level.toFixed(4)}; told: ${three.all.join(' ')}${three.all.join(' ') === one.all.join(' ') ? '' : `, and by one press: ${one.all.join(' ')}`}`);
  engineIn = real;
  await sleep(700);
  if (live) letGo();
}

// What a locked phone leaves behind: a context that stands still and will not go on.
async function afterALock() {
  const { context: stuck } = await open();
  $('play').click();
  await sleep(300);
  stuck.resume = () => new Promise(() => {}); // first of all: the page asks as soon as the sound stops
  await stuck.suspend();
  document.dispatchEvent(new Event('visibilitychange'));
  await sleep(600);
  check('after a lock the page shows that it stopped', !playing && lit === -1, `playing ${playing}, light ${lit}`);
  // A browser can tell a script from a finger, so this press has to be a real one.
  start.textContent = 'Now press Play once';
  for (let wait = 0; wait < 600 && !playing; wait++) await sleep(50);
  const pressed = performance.now();
  start.textContent = 'Run the checks';
  while (lit < 0 && performance.now() - pressed < 3000) await sleep(10);
  check('and one press starts it again', live?.context !== stuck && live?.context.state === 'running' && lit >= 0,
    `${live?.context.state ?? $('status').textContent}, the first step lit after ${(performance.now() - pressed).toFixed(0)} ms`);
  $('play').click();
  await sleep(400);
}

start.onclick = async () => {
  start.disabled = true;
  // Made in the press itself: some browsers let a page start sound only then.
  open();
  try {
    await checks();
    await afterALock();
  } catch (error) {
    check('the checks ran', false, error.stack ?? error);
  }
  restore();
  results.append(failures ? `${failures} FAILED` : 'ALL PASSED');
};
