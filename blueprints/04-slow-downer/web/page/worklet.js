registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { at: engine.place(), speed: engine.speed(), round: engine.rounds(), ended: Boolean(engine.ended()) };
  }

  change(engine, { play, seek, speed, pitch, part, training, expect, piece, complete }) {
    if (expect) engine.expect(...expect);
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    if (complete) return engine.complete();
    let taken = true;
    // The speed before the part, so that a part begins with it.
    if (speed !== undefined) taken = engine.set_speed(speed);
    if (pitch !== undefined) taken = engine.set_pitch(pitch) && taken;
    if (training) taken = engine.set_training(...training) && taken;
    if (part) taken = engine.set_part(...part) && taken;
    if (seek !== undefined) taken = engine.seek(seek) && taken;
    if (play !== undefined) taken = (play ? engine.play() : engine.pause()) && taken;
    return taken;
  }
});
