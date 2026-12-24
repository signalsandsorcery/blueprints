registerProcessor('engine', class extends EngineProcessor {
  // The lights are the beats of the bar, which go on whatever is changed. None is taken back.
  get ahead() {
    return false;
  }

  // What was told since the last block goes to the graph in one piece. The browser runs messages and process() on the same
  // thread, one after the other.
  process(...given) {
    if (!this.engine.turn()) this.port.postMessage({ refused: true });
    return super.process(...given);
  }

  // What the page sends: { patch }, all of a patch as text, or { line }, one change in the same words, such as 'osc1 > out'.
  change(engine, { patch, line }) {
    const bytes = this.bytes(patch ?? line);
    const room = engine.text_room(bytes.length);
    if (!room) return false;
    // The view is made after the call, which can move the memory.
    new Uint8Array(engine.memory.buffer, room, bytes.length).set(bytes);
    return Boolean(patch === undefined ? engine.tell() : engine.take_over());
  }

  // A worklet has no TextEncoder. These words are plain ASCII.
  bytes(words) {
    return Uint8Array.from(words, (letter) => letter.charCodeAt(0));
  }
});
