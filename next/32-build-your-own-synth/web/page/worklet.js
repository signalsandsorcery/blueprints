registerProcessor('engine', class extends EngineProcessor {
  // By hand: a key goes down, or up when the message has no key.
  tap(engine, { id, key, velocity }) {
    return key === undefined ? engine.note_off(id) : engine.note_on(id, key, velocity);
  }

  // The tune starts or stops, or the knobs moved: every control's value, in the table's order.
  change(engine, { play, values }) {
    if (play !== undefined) return play ? engine.play_tune() : engine.stop_tune();
    return values.every((value, control) => engine.set(control, value));
  }
});
