// Runs the reader beside the page, so that a long song does not hold it up. It takes { wasm } once, then questions, and answers
// them in their order.
let module;
let reader;
const begin = async () => { reader = (await WebAssembly.instantiate(module)).exports; };
const told = (length) => new TextDecoder().decode(new Uint8Array(reader.memory.buffer, reader.text(), length));

async function answer({ wasm, song, clip, points }) {
  if (wasm) {
    module = await WebAssembly.compile(wasm);
    return begin();
  }
  // Views are made after the call that returns a place: the memory may have grown in it.
  if (song) {
    const room = reader.room(song.length);
    // No room: the song is larger than a player opens, or the browser gave no memory. Then open() says so.
    if (room) new Uint8Array(reader.memory.buffer, room, song.length).set(song);
    return JSON.parse(told(reader.open()));
  }
  const at = reader.peaks(clip, points);
  return at ? new Float32Array(reader.memory.buffer, at, 2 * points).slice() : new Float32Array(2 * points);
}

let line = Promise.resolve();
onmessage = ({ data }) => {
  line = line.then(() => answer(data)).then((said) => postMessage({ said }), async (error) => {
    postMessage({ error: String(error?.message ?? error) });
    // A reader that ran out of memory is used up. The next song gets a new one.
    if (module) await begin();
  });
};
