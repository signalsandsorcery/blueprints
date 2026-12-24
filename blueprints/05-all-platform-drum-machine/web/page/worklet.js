registerProcessor('engine', class extends EngineProcessor {
  tap(engine, { pad, value }) {
    return engine.tap(pad, value);
  }

  change(engine, { pattern, play }) {
    if (play !== undefined) return play ? engine.play() : engine.stop();
    pattern.steps.forEach((row, pad) => row.forEach((value, step) => engine.set_step(pad, step, value)));
    return engine.apply(pattern.meter === '7/8', pattern.tempo * 1000, pattern.swing);
  }
});
