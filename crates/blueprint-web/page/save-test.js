// What the proof of a page that calls saveFile() gets with it.

// The two sides of a WAV file of 32-bit floats, read here with no help from the engine that made it.
async function wavSamples(blob) {
  const bytes = await blob.arrayBuffer();
  const view = new DataView(bytes);
  for (let at = 12; at < bytes.byteLength;) {
    const size = view.getUint32(at + 4, true);
    if (view.getUint32(at) === 0x64617461) { // "data"
      const both = new Float32Array(bytes.slice(at + 8, at + 8 + size));
      return [0, 1].map((side) => both.filter((_, n) => n % 2 === side));
    }
    at += 8 + size + (size % 2);
  }
  throw new Error('the saved file has no sound');
}

// Whether the page asks to stay when somebody leaves it or loads it again. Nobody does here, so the browser shows nothing.
const asksToStay = () => !dispatchEvent(new Event('beforeunload', { cancelable: true }));

// A file of a loop against what the audio thread plays: `file` is one side of it, and `heard` the same side as it is rendered with
// no loudspeaker, the file's part of it beginning on frame `from`. It has to be the same samples, and where the file ends the sound has
// to go on as the file begins.
function checkLoop(name, file, heard, from) {
  const long = file.length;
  const most = (count, difference) => { let most = 0; for (let n = 0; n < count; n++) most = Math.max(most, Math.abs(difference(n))); return most; };
  const off = heard.length < from + long ? Infinity : most(long, (n) => file[n] - heard[from + n]);
  const loud = most(long, (n) => file[n]);
  check(`${name}: the file is what is heard, sample for sample`, off === 0 && loud > 0.01, `${long} frames, the loudest is ${loud.toFixed(3)}, ${off} off`);
  const late = most(long - 1, (n) => file[n] - heard[from + n + 1]);
  check(`${name}: one frame late would be noticed`, late > 1e-4, `${late.toFixed(4)} off`);
  // From its last sample to its first there is no larger step than the sound makes by itself in the 20 ms around it. A sound whose
  // tones run on freely begins each round a little differently. One that does not goes on as the file begins.
  const step = most(long - 1, (n) => (n < 960 || n >= long - 961 ? file[n + 1] - file[n] : 0));
  const join = Math.abs(file[0] - file[long - 1]);
  const goesOn = heard.length < from + long + 1 ? NaN : Math.abs(heard[from + long] - file[0]);
  check(`${name}: it goes round with no click`, join <= Math.max(step, 1e-4) || goesOn < 1e-4, `a step of ${join.toFixed(4)} at the join and up to ${step.toFixed(4)} around it; what is heard next begins ${goesOn.toExponential(1)} beside it`);
}

// Presses the page's Save button, and gives the file and its name. It is not downloaded.
async function pressSave() {
  const real = saveFile;
  let late;
  try {
    return await new Promise((done, fail) => {
      late = setTimeout(() => fail(new Error('Save gave no file')), 30000);
      saveFile = (blob, name) => done({ blob, name });
      $('save').click();
    });
  } finally {
    clearTimeout(late);
    saveFile = real;
  }
}
