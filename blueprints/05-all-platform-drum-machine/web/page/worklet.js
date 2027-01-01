registerProcessor('engine', class extends EngineProcessor {
  // By hand: other sounds, a drum to strike, or both. The new sound is the one that is struck.
  tap(engine, { sounds, pad, value }) {
    const chosen = !sounds || engine.choose(+sounds.join(''));
    return chosen && (pad === undefined || engine.tap(pad, value));
  }

  change(engine, { pattern, play }) {
    if (play !== undefined) return play ? engine.play() : engine.stop();
    pattern.steps.forEach((row, pad) => row.forEach((value, step) => engine.set_step(pad, step, value)));
    return engine.apply(...pattern.meter.split('/').map(Number), pattern.tempo * 1000, pattern.swing);
  }
});
