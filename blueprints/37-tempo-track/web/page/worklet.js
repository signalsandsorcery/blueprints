registerProcessor('engine', class extends EngineProcessor {
  // What the page sends: { plan }, the tempo line as numbers; { play }, true or false; { levels: [notes, loop] }, two gains;
  // { loop: { rate, channels } }, a loop's samples and their sample rate; { own: true }, the loop that the engine comes with.
  change(engine, { plan, play, levels, loop, own }) {
    if (play !== undefined) return Boolean(play ? engine.play() : engine.stop());
    if (levels) return Boolean(engine.levels(...levels));
    if (own) return Boolean(engine.loop_own());
    if (loop) {
      if (!engine.loop_room(loop.channels.length, loop.channels[0].length)) return false;
      // The view is made after the call, which can move the memory.
      loop.channels.forEach((channel, n) => new Float32Array(engine.memory.buffer, engine.loop_channel(n), channel.length).set(channel));
      return Boolean(engine.loop_take(loop.rate));
    }
    const room = engine.plan_room(plan.length);
    if (!room) return false;
    new Float64Array(engine.memory.buffer, room, plan.length).set(plan);
    return Boolean(engine.apply());
  }

  // About thirty times a second: where it is in the song, the tempo there, and how far the loop is from its place.
  about(engine) {
    return { place: engine.place(), tempo: engine.tempo(), off: engine.off() };
  }
});
