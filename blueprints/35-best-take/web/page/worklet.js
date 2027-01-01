registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { at: engine.place() };
  }

  change(engine, { expect, piece, complete, plan, seek, play }) {
    if (expect) engine.expect(expect);
    if (piece) {
      piece.forEach((take, n) => new Float32Array(engine.memory.buffer, engine.landing(n), take.length).set(take));
      engine.arrived(piece[0].length);
    }
    if (complete) return engine.complete();
    let taken = true;
    if (plan) taken = plan.every(([from, take]) => engine.plan_piece(from, take)) && engine.plan_complete();
    if (seek !== undefined) taken = engine.seek(seek) && taken;
    if (play !== undefined) taken = (play ? engine.play() : engine.stop()) && taken;
    return taken;
  }
});
