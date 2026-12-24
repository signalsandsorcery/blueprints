registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { at: engine.place(), ended: Boolean(engine.ended()) };
  }

  change(engine, { play, span, plan, expect, piece, complete }) {
    if (expect) engine.expect(...expect);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    if (complete) return engine.complete();
    if (plan) {
      // The address first: asking for it can move the memory.
      const room = engine.plan_room(plan.length);
      new Float64Array(engine.memory.buffer, room, plan.length).set(plan);
      return engine.show();
    }
    if (span) return engine.set_span(...span);
    if (play !== undefined) return play === false ? engine.stop() : engine.play(play);
    return true;
  }
});
