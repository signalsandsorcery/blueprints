registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { at: engine.place(), ended: Boolean(engine.ended()), loud: Boolean(engine.too_loud()) };
  }

  change(engine, { play, again, plan, expect, piece, complete }) {
    if (expect) engine.expect(...expect);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    if (complete) return engine.complete();
    let taken = true;
    if (plan) {
      // The address first: asking for it can move the memory.
      const room = engine.plan_room(plan.length);
      new Float64Array(engine.memory.buffer, room, plan.length).set(plan);
      taken = engine.plan();
    }
    if (again !== undefined) taken = engine.set_again(again) && taken;
    // A frame to play from, or false to stop.
    if (play !== undefined) taken = (play === false ? engine.stop() : engine.play(play)) && taken;
    return taken;
  }
});
