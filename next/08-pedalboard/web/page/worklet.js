registerProcessor('engine', class extends EngineProcessor {
  // Nothing here is played by hand.
  tap() { return true; }

  change(engine, { play, set, arrange, tend, expect, piece, complete }) {
    if (expect) engine.expect(...expect);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    let taken = !complete || Boolean(engine.complete());
    for (const [pedal, knob, value] of set ?? []) taken = Boolean(engine.set(pedal, knob, value)) && taken;
    if (arrange) taken = Boolean(engine.arrange(...[0, 1, 2, 3].map((n) => arrange[n] ?? -1))) && taken;
    // A new order has two steps. The second may ask for memory, so it is taken here and not in the callback.
    if (tend) engine.tend();
    if (play !== undefined) taken = Boolean(play ? engine.play() : engine.stop()) && taken;
    return taken;
  }
});
