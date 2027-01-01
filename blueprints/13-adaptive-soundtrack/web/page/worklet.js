registerProcessor('engine', class extends EngineProcessor {
  // Frames are counted by the engine. The page counts as the browser does, which is ahead by `lead`.
  about(engine) {
    const next = engine.next_place();
    return { bridge: Boolean(engine.on_bridge()), since: this.lead + engine.since(), next, leaves: next < 0 ? 0 : this.lead + engine.leaves() };
  }

  change(engine, { play, go, danger, expect, piece, complete }) {
    if (play !== undefined) return play ? engine.play() : engine.stop();
    if (go !== undefined) return engine.go(go);
    if (danger !== undefined) return engine.danger(danger);
    if (expect) engine.expect(expect.channels, expect.frames);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    return complete ? engine.complete() : true;
  }
});
