// Starting the sound, and following what is heard. Every blueprint's page begins with this.
//
// The page's own script says how it looks. It has: first(), the messages the engine takes before its first block;
// level(), the volume from 0 to 1; light(step), to move the light from `lit` to a step, -1 for none; showPlaying(), to
// draw `playing`; and say(text), for a line of text. light() also gets the whole message, for a worklet with about().
//
// An engine may say more than steps: that a note was played, for one. A page that has engineSays(message) gets every
// message of its worklet that has no `step`, as it arrives. A page without it needs none: then every message is a step.

const $ = (id) => document.getElementById(id);

const text = (id) => $(id).textContent;
const wasm = Uint8Array.from(atob(text('engine').trim()), (c) => c.charCodeAt(0)).buffer;

// The engine as a node in `context`. `messages` are those it takes before its first block.
async function engineIn(context, messages) {
  // A data: address and not a blob: one, which browsers refuse to a page opened from a file.
  await context.audioWorklet.addModule(`data:text/javascript,${encodeURIComponent(text('worklet'))}`);
  return new AudioWorkletNode(context, 'engine', {
    numberOfInputs: engineInputs, outputChannelCount: [2], processorOptions: { wasm, first: messages },
  });
}

let playing = false;
let sound; // a promise of { context, node, volume }, made at the first press: browsers want a person to start sound
let context;
let contextRate; // the sample rate to run at. A page that sets none gets the device's own
let engineInputs = 0; // inputs of the engine's node. A page that records sets 1 and joins its sources to `live.node`
let live; // the same once it is ready
let coming = []; // steps the engine has announced that are not heard yet
let lit = -1;

function open() {
  sound ??= (async () => {
    if (!isSecureContext || !window.AudioWorkletNode) {
      throw new Error('this browser plays it only from a web address that starts with https.');
    }
    // iPhones play a page through the ringer switch unless it says that it is music.
    if (navigator.audioSession) navigator.audioSession.type = 'playback';
    context = new AudioContext({ latencyHint: 'interactive', sampleRate: contextRate });
    context.resume(); // still inside the press, which is when a phone allows it
    const node = await engineIn(context, first());
    const volume = new GainNode(context, { gain: level() });
    node.connect(volume).connect(context.destination);
    node.port.onmessage = ({ data }) => {
      if (data.refused) say('The engine refused that change.');
      else if (data.from !== undefined) coming = coming.filter(({ frame }) => frame < data.from);
      else if (data.step === undefined && typeof engineSays === 'function') engineSays(data);
      else {
        coming.push(data);
        followUnseen();
      }
    };
    node.onprocessorerror = () => say('The sound stopped. Reload the page to start it again.');
    const mine = live = { context, node, volume };
    context.onstatechange = () => heldBack(mine);
    // The page may have changed while the engine started.
    for (const message of first()) node.port.postMessage(message);
    return live;
  })();
  sound.catch((error) => {
    say(`No sound: ${error.message}`);
    sound = undefined;
    setPlaying(false);
  });
  return sound;
}

async function send(message) {
  const { node } = await open();
  // Not awaited: it settles only when the browser lets the page play.
  if (context.state !== 'running') context.resume();
  node.port.postMessage(message);
}

// Safari lets a finger start sound when it is lifted, not when it lands, and a pad is struck when it lands.
document.addEventListener('click', () => { if (context && context.state !== 'running') context.resume(); });

// A locked phone, a call or another app can stop the sound, and not every browser starts it again. When the page is
// looked at, ask for it. If it still stands still, let go of it: the next press makes a new one, inside that press.
document.addEventListener('visibilitychange', async () => {
  if (document.hidden) {
    sendLast();
    followUnseen();
  }
  if (document.hidden || !live) return;
  const was = live;
  was.context.resume();
  const at = was.context.currentTime;
  await new Promise((done) => setTimeout(done, 400));
  if (document.hidden || live !== was || was.context.currentTime > at) return;
  letGo();
});

// A call or another app can also stop the sound under somebody's eyes. Then ask for it again, and if it does not come, say why nothing is
// heard. The engine keeps all it has: the browser may start it again a minute later.
let saidHeld = false;
async function heldBack(was) {
  if (document.hidden || live !== was) return; // a hidden page is asked when it is looked at
  if (was.context.state === 'running') {
    if (saidHeld) say('');
    saidHeld = false;
  } else if (playing) {
    was.context.resume();
    await new Promise((done) => setTimeout(done, 400));
    if (document.hidden || live !== was || was.context.state === 'running') return;
    saidHeld = true;
    say('The browser holds the sound back. It goes on when the browser lets it.');
  }
}

// Give the sound back to the browser. The next press makes a new one.
function letGo() {
  live.node.port.onmessage = null;
  live.context.close();
  sound = live = context = undefined;
  if (saidHeld) say('');
  saidHeld = false;
  coming = [];
  readings = [];
  move(-1);
  setPlaying(false);
}

function setLevel() {
  live?.volume.gain.setTargetAtTime(level(), live.context.currentTime, 0.01);
}

// Tell a running engine about a change. If there is none yet, it gets first() when it starts.
let sending;
function tell(message) {
  if (!live) return;
  // At most one message for each picture, the last one: a slider can move many times between two.
  if (!sending) requestAnimationFrame(sendLast);
  sending = message;
  // A hidden page gets no pictures.
  if (document.hidden) sendLast();
}
function sendLast() {
  if (sending) live?.node.port.postMessage(sending());
  sending = undefined;
}

// The context's time at the loudspeaker, in seconds, less the page's own clock. The context renders ahead of what is
// heard, by up to a third of a second with some wireless headphones, so a light that followed `currentTime` would run
// early. Undefined as long as nothing is heard.
function clockReading({ context }) {
  const said = context.getOutputTimestamp?.();
  const known = said?.contextTime > 0 && said.performanceTime > 0;
  // A context that has just started says 0 until the first sound is out, and says 0 for the loudspeaker's delay as well: a
  // light that believed it would run early by all of that delay. A browser that still says 0 after three seconds has no
  // better answer to give.
  if (said && !known && context.currentTime < 3) return undefined;
  const reckoned = context.currentTime - (context.outputLatency || context.baseLatency || 0) - performance.now() / 1000;
  // Not every browser takes the loudspeaker's delay into its answer, so the later of the two is used.
  return known ? Math.min(said.contextTime - said.performanceTime / 1000, reckoned) : reckoned;
}

// The frame at the loudspeaker now, or -1 as long as nothing is heard. Single readings jump by some milliseconds when the
// computer is busy, so this takes the latest-running of the last half second: the light may then be a few milliseconds
// behind, but not ahead.
let readings = [];
function heardFrame(running) {
  const reading = clockReading(running);
  if (reading !== undefined) readings.push(reading);
  if (readings.length > 30) readings.shift();
  if (!readings.length) return -1;
  return (Math.min(...readings) + performance.now() / 1000) * running.context.sampleRate;
}

// Play and Stop so far. A press that waits until the sound has started then sees whether another one came after it: only the
// last may speak to the engine. Play and Stop as two messages would be heard, if a block of sound came between them, and Play
// twice would start twice.
let presses = 0;

function setPlaying(on) {
  presses += 1;
  playing = on;
  showPlaying();
}

async function toggle() {
  setPlaying(!playing);
  const mine = presses;
  if (playing) requestAnimationFrame(follow);
  try { await open(); } catch { return; } // open() has said why
  if (mine === presses) send({ play: playing });
}

function move(step, message) {
  light(step, message);
  lit = step;
}

// Move the light to the step that is heard now, over each one before it: a page may have work to do at every step.
function catchUp() {
  if (!live) return;
  const heard = heardFrame(live);
  while (coming.length && coming[0].frame <= heard) {
    const next = coming.shift();
    move(next.step, next);
  }
}

function follow() {
  catchUp();
  if (playing || lit >= 0 || coming.length) requestAnimationFrame(follow);
}

// The sound of a hidden page goes on, but it gets no pictures. Then a timer does what follow() does. Browsers let it run
// about once a second, which is enough when nobody looks.
let unseen;
function followUnseen() {
  if (!document.hidden || !coming.length) return;
  unseen ??= setTimeout(() => {
    unseen = undefined;
    catchUp();
    followUnseen();
  }, 100);
}
