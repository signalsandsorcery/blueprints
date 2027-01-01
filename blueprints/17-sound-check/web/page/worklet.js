registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { calls: engine.calls(), late: engine.late(), period: engine.period() };
  }

  change(engine, { tone, count }) {
    if (tone !== undefined) engine.tone(tone);
    if (count !== undefined) engine.count(count);
    return true;
  }

  process(inputs, outputs) {
    // The only clock there is on this thread.
    this.engine.called(Date.now());
    return super.process(inputs, outputs);
  }
});
