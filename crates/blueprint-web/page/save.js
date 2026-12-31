// Giving a person a file. A page whose app.js names saveFile() has this part.
//
// `blob` goes to the browser as a file called `name`: it is downloaded, or the browser asks where to put it.
function saveFile(blob, name) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60000); // not at once: the browser may ask first, and only then read it
}

// The WAV file that `desk`, the engine's module, has begun: its bytes are at saved(), saved_bytes() of them, and save_piece()
// makes the next ones as long as there are any. The page can draw and be pressed in between.
async function wavInPieces(desk) {
  const parts = [];
  let since = performance.now();
  do {
    parts.push(new Uint8Array(desk.memory.buffer, desk.saved(), desk.saved_bytes()).slice());
    // A hidden page has nothing to draw, and its timers wait for a second each.
    if (performance.now() - since > 12 && !document.hidden) {
      await new Promise((done) => setTimeout(done));
      since = performance.now();
    }
  } while (desk.save_piece());
  const file = new Blob(parts, { type: 'audio/wav' });
  // The header came first and says how long the file is. An engine that gave up on the way has made less.
  const header = new DataView(parts[0].buffer);
  if (header.byteLength < 8 || (header.getUint32(0) === 0x52494646 && header.getUint32(4, true) + 8 !== file.size)) throw new Error('the engine did not finish the file');
  return file;
}
