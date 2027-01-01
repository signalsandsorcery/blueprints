registerProcessor('engine', class extends EngineProcessor {
  // By hand: a key goes down, or up when the message has no key.
  tap(engine, { id, key, velocity }) {
    return key === undefined ? engine.note_off(id) : engine.note_on(id, key, velocity);
  }

  // The tune starts or stops, or the knobs moved: every control's value, in the table's order.
  //
  // Of the knobs only the latest message is kept, and the engine is told before the next block. Messages can pile up
  // while the browser holds the sound back, on a locked phone for one. However many there are, the engine then gets
  // one value for each control that moved, and it is the last one.
  change(engine, { play, values }) {
    if (play !== undefined) return play ? engine.play_tune() : engine.stop_tune();
    this.wanted = values;
    return engine.steps_again();
  }

  process(inputs, outputs) {
    if (this.wanted) {
      this.has ??= [];
      // A value the engine did not take is not remembered, so the next block brings it again.
      const taken = this.wanted.map((value, control) => {
        if (value !== this.has[control] && this.engine.set(control, value)) this.has[control] = value;
        return value === this.has[control];
      });
      if (taken.every(Boolean)) this.wanted = undefined;
    }
    return super.process(inputs, outputs);
  }
});
