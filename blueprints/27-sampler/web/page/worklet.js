registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    const keys = [];
    for (let key; (key = engine.light_key(keys.length));) keys.push(key);
    return { keys };
  }

  // By hand: a key goes down, or up.
  tap(engine, { down, up, velocity }) {
    return down === undefined ? engine.let_go(up) : engine.press(down, velocity);
  }

  change(engine, { play, patch, expect, piece, complete }) {
    if (expect) engine.expect(...expect);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    if (patch) {
      // The address first: asking for it can move the memory.
      const room = engine.patch_room();
      new Float64Array(engine.memory.buffer, room, patch.length).set(patch);
      return complete ? engine.complete() : engine.set_patch();
    }
    if (play !== undefined) return play ? engine.play() : engine.stop();
    return true;
  }
});
