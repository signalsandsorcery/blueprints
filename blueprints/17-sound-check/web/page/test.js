// The sound check's own checks.

async function theTone(rate) {
  const { samples } = await render(rate, 3, [{ tone: true, count: true }]);
  const steady = samples.subarray(rate, 2 * rate);
  const loudest = steady.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  let turns = 0;
  for (let n = 1; n < steady.length; n++) if (steady[n - 1] < 0 && steady[n] >= 0) turns += 1;
  const level = 20 * Math.log10(loudest);
  check(`${rate} Hz: the tone is as soft as the page says`, Math.abs(level + paper.softer()) < 0.05, `${level.toFixed(2)} dB`);
  check(`${rate} Hz: and on its note`, Math.abs(turns - 440) <= 1, `${turns} turns a second`);
}

async function thePage() {
  $('silent').checked = true;
  $('silent').onchange();
  check('the page says before that nothing will be heard', $('warning').textContent.includes('hear nothing'), $('warning').textContent);
  measure();
  await sleep(3000);
  check('it counts down', !$('during').hidden && +$('left').textContent < SECONDS, `${$('left').textContent} left, ${$('live').textContent}`);
  $('stop').click();
  check('Stop goes back', $('during').hidden && !$('before').hidden, 'the first page');
  await sleep(1000);
  $('play').click();
  // The deliberate break: this thread stands still for a while. The audio thread must go on, and the result must not
  // call it late for that.
  await sleep(5000);
  for (const until = performance.now() + 700; performance.now() < until;);
  for (let wait = 0; wait < 500 && $('after').hidden; wait++) await sleep(100);
  const text = $('text').value;
  results.append(`${text}\n`);
  check('the result is there', text.startsWith('Sound check: ') && !text.includes('NaN') && !text.includes('undefined'), $('lead').textContent);
  check('it has a figure for each line', $('figures').querySelectorAll('dd').length === 9, `${$('figures').querySelectorAll('dd').length} lines`);
  await sleep(800);
  check('and the sound is given back', live === undefined, 'no context is open');
}

const restore = () => show('before');

async function checks() {
  await theTone(48000);
  await theTone(44100);
  await thePage();
  // With the tone: its output goes to the check alone, and not to the loudspeaker.
  $('silent').checked = false;
  await stopWhileItStarts(undefined, () => $('stop').click());
  $('silent').checked = true;
}
