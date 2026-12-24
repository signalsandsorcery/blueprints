// The explorer's own checks.

const PPQ = 26880; // ticks in a quarter note, as `procession` counts them

const setSong = (next) => change(() => { song = { ...song, ...next }; });

function sayings() {
  const names = ({ chords }) => chords.map(({ symbol }) => symbol).join(' ');
  const c = describe({ pitch: 0, scale: 0, sevenths: false });
  check('C major has the chords in every book', names(c) === 'C Dm Em F G Am Bdim', names(c));
  const cSharp = describe({ pitch: 1, scale: 2, sevenths: true });
  check('C sharp harmonic minor too, with the right names', names(cSharp) === 'C♯m(maj7) D♯m7♭5 Emaj7♯5 F♯m7 G♯7 Amaj7 B♯dim7', names(cSharp));

  setSong({ pitch: 0, scale: 0, sevenths: false });
  chosen = -1;
  const press = (n) => document.body.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, code: `Digit${n}`, key: `${n}` }));
  press(5);
  const good = cards.filter((card) => card.classList.contains('good')).map((card) => card.children[1].textContent);
  check('after G the page points to C', good.join() === 'C', good.join());
  const lit = [...pianoKeys].filter(([, button]) => button.classList.contains('on')).map(([, button]) => button.textContent);
  check('the piano shows G, and G, B and D', lit.join(' ') === 'G G B D' || lit.join(' ') === 'G B D G', lit.join(' '));
  press(1);
  check('and says why C is next', $('why').textContent.startsWith('G → C Tension goes home.'), $('why').textContent);
}

// A finger needs keys that are wide enough, and every key must be in reach.
function pianoForFingers() {
  const wide = (number) => pianoKeys.get(number).getBoundingClientRect().width;
  if (innerWidth > 720) return;
  check('a finger can hit the keys of the piano', wide(43) >= 40 && wide(44) >= 30, `white ${wide(43).toFixed(0)}, black ${wide(44).toFixed(0)} pixels`);
  const box = $('piano').getBoundingClientRect();
  const seen = new Set();
  const look = () => {
    for (const [number, button] of pianoKeys) {
      const { left, right } = button.getBoundingClientRect();
      if (left >= box.left - 1 && right <= box.right + 1) seen.add(number);
    }
  };
  for (let left = 0; left <= $('piano').scrollWidth; left += Math.floor(box.width / wide(43)) * wide(43)) {
    movePiano(left, 'instant');
    look();
  }
  check('and all of them can be brought into view', seen.size === pianoKeys.size, `${seen.size} of ${pianoKeys.size}`);
  on = -1;
  press(0);
  const chord = [...pianoKeys].filter(([number, button]) => number >= 52 && button.classList.contains('on')).map(([, button]) => button.getBoundingClientRect());
  check('a chord moves the piano to its keys', chord.length > 2 && chord.every(({ left, right }) => left >= box.left - 1 && right <= box.right + 1), `${chord.length} keys in view`);
}

// Where every beat must sound, worked out here from the tempo and the meters and nothing else.
function beatsOf({ bars, tempo }, rate) {
  const beats = [];
  let tick = 0;
  for (const { meter } of bars) {
    const { name, beats: count, groups } = METERS[meter];
    for (let beat = 0; beat < count; beat++) {
      beats.push({ tick, sound: beat === 0 ? 0 : groups.includes(beat) ? 1 : 2 });
      tick += name.endsWith('8') ? PPQ / 2 : PPQ;
    }
  }
  const frame = (at) => Math.ceil(((at / PPQ) * 60 * rate) / tempo - 1e-6);
  return { beats: beats.map((beat) => ({ ...beat, frame: frame(beat.tick) })), length: frame(tick) };
}

async function exactBeats(text, tempo, rate) {
  setSong({ bars: barsOf(text), tempo, chords: false, clicks: true });
  const { beats, length } = beatsOf(song, rate);
  const { samples, lights } = await render(rate, (2 * length) / rate, [...first(), { play: true }]);
  const origin = lights[0]?.frame ?? 0;
  // Each of the three clicks by itself: its first time in the song.
  const click = Math.ceil(0.03 * rate);
  const ones = [0, 1, 2].map((sound) => {
    const at = beats.find((beat) => beat.sound === sound)?.frame;
    return at === undefined ? undefined : samples.slice(origin + at, origin + at + click);
  });
  const hits = [0, length].flatMap((round) => beats.map(({ frame, sound }, step) => ({ frame: origin + round + frame, one: ones[sound], step })))
    .filter(({ frame }) => frame + click < samples.length);
  const name = `${song.bars.map(({ meter }) => METERS[meter].name).join(' ')}, ${tempo} bpm, ${rate} Hz`;
  const left = difference(samples, hits);
  check(`${name}: every beat sounds on its frame`, left < 1e-5, `${hits.length} clicks; the output minus each click at its frame leaves ${left.toExponential(1)}`);
  const seen = difference(samples, hits.map((hit, n) => (n === 3 ? { ...hit, frame: hit.frame + 1 } : hit)));
  check(`${name}: one beat one frame off would show`, seen > 1e-3, `it leaves ${seen.toExponential(1)}`);
  const wrong = hits.filter(({ frame, step }, n) => lights[n]?.frame !== frame || lights[n]?.step !== step);
  check(`${name}: the light is told the same frames`, wrong.length === 0, `${hits.length - wrong.length} of ${hits.length}`);
}

async function speed() {
  const full = { ...song, sevenths: true, chords: true, clicks: true, tempo: 180, bars: barsOf('14 24 34 44 54 64 74 14') };
  const { samples, ms } = await render(48000, 60, [{ song: full }, { play: true }]);
  const peak = samples.reduce((most, x) => Math.max(most, Math.abs(x)), 0);
  check('the fullest song stays under the limiter’s ceiling', peak > 0.3 && peak <= 0.708, `peak ${peak.toFixed(3)}`);
  const share = ms / 600;
  check('it is far faster than it needs to be', share < 25, `60 s took ${ms.toFixed(0)} ms, ${share.toFixed(2)} % of one core`);
}

function links() {
  const songs = Object.values(EXAMPLES).map((example) => ({ ...song, ...example, pitch: 11 }));
  check('a link gives the same song back', songs.every((s) => write(read(write(s))) === write(s)), write(songs[3]));
  const broken = ['', '1', '2-0-0-3-100-3-10', '1-12-0-3-100-3-10', '1-0-5-3-100-3-10', '1-0-0-3-100-3-80', '1-0-0-3-100-3-1', '1-0-0-3-100-3-101010101010101010'];
  check('a broken link is refused', broken.every((t) => read(t) === null), `${broken.length} kinds`);
  check('the last change is stored', store.get('song') === write(song), store.get('song'));
}

async function lightOnTheBeats() {
  setSong({ bars: barsOf('10 54'), tempo: 120, chords: false, clicks: true });
  await sleep(4000); // until what was struck before has rung out
  const litStep = () => [...$('bars').querySelectorAll('.dots i')].findIndex((dot) => dot.classList.contains('lit'));
  await lightAndSound(11, 20, litStep, async () => {
    await sleep(4000);
    setDial('tempo', 97);
    await sleep(4500);
  });
}

const mine = song;
const restore = () => change(() => { song = mine; });

async function checks() {
  sayings();
  pianoForFingers();
  await exactBeats('10 24 32', 120, 48000);
  await exactBeats('14 43 11', 133, 44100);
  links();
  await speed();
  await aChangeBeforeHiding(() => setDial('tempo', 90), ({ song }) => song?.tempo === 90);
  await lightOnTheBeats();
  await stopWhileItStarts();
}
