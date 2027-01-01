// The soundtrack's own checks.

// The song's sounds as the messages that the worklet takes: composed ones, or a click for each.
async function songMessages(clicks) {
  const messages = [];
  game.compose(0);
  for (let count = game.sounds(), at = 0; at < count; at++) {
    // Of a place only one layer clicks, so that no two clicks fall together. The files are, for each place, its bed, tune,
    // pulse and danger; then the four bridges.
    const sides = clicks
      ? [Float32Array.of(at >= 16 || at % 4 === 1 ? 0.9 : 0, 0, 0, 0)]
      : (() => {
        const frames = game.compose(at);
        return Array.from({ length: game.made_channels() }, (_, side) => new Float32Array(game.memory.buffer, game.made(side), frames).slice());
      })();
    const [frames, piece] = [sides[0].length, game.piece_frames()];
    messages.push({ expect: { channels: sides.length, frames } });
    for (let from = 0; from < frames; from += piece) messages.push({ piece: sides.map((side) => side.slice(from, from + piece)) });
    messages.push({ complete: true });
    await breathe();
  }
  return messages;
}

// Frames that are loud after a hundredth of a second with none as loud.
function onsets(samples, rate) {
  const found = [];
  let quiet = Infinity;
  samples.forEach((x, n) => {
    quiet += 1;
    if (Math.abs(x) <= 0.3) return;
    if (quiet > rate / 100) found.push(n);
    quiet = 0;
  });
  return found;
}

async function exactFrames(rate) {
  // The camp's bar, the bridge and the ravine's round of eight bars end after 17.3 seconds.
  const { samples, lights } = await render(rate, 18, [...await songMessages(true), { danger: 1 }, { go: 2 }, { play: true }]);
  const began = lights.filter((l, n) => l.step >= 0 && l.since !== lights[n - 1]?.since).map(({ since }) => since);
  const heardAt = onsets(samples, rate);
  // The first click comes before the danger dial has opened the filter, so it is not loud.
  check(`${rate} Hz: everything begins on the frame the page is told`, began.length > 3 && heardAt.join() === began.slice(1).join(), `${began.length} reports; heard at ${heardAt.join(', ')}`);
  const [camp, bridge, ravine, again] = began;
  // Whole numbers: a bar of the camp has 4 beats at 84 a minute, the bridge and the ravine 4 at 150, and a round 8 bars.
  const bar = (beats, bpm) => Math.ceil((beats * 60 * rate) / bpm);
  check(`${rate} Hz: a bar, the bridge and a round are as long as they should be`,
    bridge - camp === bar(4, 84) && ravine - bridge === bar(4, 150) && again - ravine === bar(32, 150),
    `${bridge - camp}, ${ravine - bridge} and ${again - ravine} frames`);
}

async function speed() {
  const { ms, samples } = await render(48000, 60, [...await songMessages(false), { go: 3 }, { danger: 1 }, { play: true }]);
  const loud = samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  check('it is far faster than it needs to be', ms < 15000 && loud > 0.05, `60 s took ${ms.toFixed(0)} ms, ${(ms / 600).toFixed(2)} % of one core; the loudest frame is ${loud.toFixed(2)}`);
}

async function until(what, ms = 9000) {
  for (const end = performance.now() + ms; performance.now() < end; await sleep(10)) if (what()) return true;
  return Boolean(what());
}
const key = (name, type = 'keydown') => document.body.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, key: name }));

async function thePage() {
  const begun = performance.now();
  $('play').click();
  check('Play begins', await until(() => heard?.step === 0, 60000), `heard after ${((performance.now() - begun) / 1000).toFixed(1)} s: ${$('now').textContent}`);
  await sleep(1200);
  $('site3').click();
  check('a tap on a place walks there and counts the beats', await until(() => /^On to the keep in \d+ beats?$/.test($('next').textContent)), $('next').textContent);
  check('the bridge is heard', await until(() => heard?.bridge && heard.step === 3), $('now').textContent);
  check('and then the place', await until(() => heard && !heard.bridge && heard.step === 3), $('now').textContent);

  // Somebody thinks again before the bar.
  const { x, y } = SITES[2];
  walkTo(x, y);
  await until(() => heard?.next === 2);
  const announced = heard?.next;
  walkTo(SITES[3].x, SITES[3].y);
  const back = await until(() => heard?.next === -1 || heard?.bridge);
  check('a change of mind before the bar changes nothing', announced !== 2 || back, `announced ${announced}, then ${$('next').textContent || 'nothing'}`);

  const from = at(0);
  key('ArrowLeft');
  await sleep(500);
  key('ArrowLeft', 'keyup');
  check('an arrow key walks', at(0)[0] < from[0] - 2, `${(from[0] - at(0)[0]).toFixed(1)} to the left`);
  key('w');
  const near = await until(() => game.nearness() > 0.5, 15000);
  check('the wolf comes when it is woken', near && awake && $('wolf').ariaPressed === 'true', `${game.nearness().toFixed(2)} near`);
  key('w');
  key(' ');
  check('Space pauses', await until(() => !heard && !playing), $('now').textContent);
  key(' ');
  check('and plays on', await until(() => heard && playing), $('now').textContent);
  key(' ');
  await until(() => !heard);
}

const restore = () => walkTo(SITES[0].x, SITES[0].y);

async function checks() {
  await until(() => !composed || $('status').textContent === '', 60000);
  await exactFrames(48000);
  await exactFrames(44100);
  await speed();
  await thePage();
}
