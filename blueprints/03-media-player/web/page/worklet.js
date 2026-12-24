registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { id: engine.track(), at: engine.place(), ended: Boolean(engine.ended()) };
  }

  change(engine, { play, seek, loop, gain, track, next, forget, expect, piece, complete }) {
    if (play !== undefined) return play ? engine.play() : engine.stop();
    if (seek !== undefined) return engine.seek(seek);
    if (loop !== undefined) return engine.set_loop(...loop ?? [0, 0]);
    if (gain !== undefined) return engine.set_gain(gain);
    if (track) return engine.switch_to(track.id, track.gain, track.at);
    if (next !== undefined) return next ? engine.set_next(next.id, next.gain) : engine.no_next();
    if (piece) {
      piece.forEach((channel, at) => new Float32Array(engine.memory.buffer, engine.landing(at), channel.length).set(channel));
      engine.arrived(piece[0].length);
    }
    if (expect) engine.expect(expect.id, expect.rate, expect.channels, expect.frames);
    if (forget !== undefined) engine.forget(forget);
    return complete ? engine.complete() : true;
  }
});
