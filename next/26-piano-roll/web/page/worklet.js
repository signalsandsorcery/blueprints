registerProcessor('engine', class extends EngineProcessor {
  // A piano key: { key, velocity } presses it, { key, up: true } lets it go.
  tap(engine, { key, velocity, up }) {
    return up ? engine.release_key(key) : engine.press_key(key, velocity);
  }

  change(engine, { plan, play, loop }) {
    if (loop !== undefined) return engine.set_loop(loop);
    // true, as the shared toggle() says it, is from the beginning. A number is a tick.
    if (play !== undefined) return play === false ? engine.stop() : engine.play(play === true ? 0 : play);
    const at = engine.plan_room(plan.length);
    new Float64Array(engine.memory.buffer, at, plan.length).set(plan);
    return engine.apply();
  }

  // Where the playhead is on the frame of the step, and how far it goes with each frame.
  about(engine) {
    return { at: engine.light_tick(), perFrame: engine.per_frame() };
  }
});
