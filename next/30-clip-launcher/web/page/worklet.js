registerProcessor('engine', class extends EngineProcessor {
  // The reports of this engine are about what it has just done: a press takes none of them back.
  get ahead() {
    return false;
  }

  tap() {
    return false;
  }

  // What the page sends:
  //   { tempo }                      make the loops for this tempo; the first message of all
  //   { press: [kind, track, scene] }  see press() in src/lib.rs
  change(engine, { tempo, press }) {
    let taken = true;
    if (tempo) taken = engine.tempo(tempo);
    if (press) taken = engine.press(...press) && taken;
    return Boolean(taken);
  }

  // `at` is the output frame as the engine counts it, for note() and save(). `number` of a clip that waits is counted so too.
  about(engine) {
    return { what: engine.what(), track: engine.track(), scene: engine.scene(), number: engine.number(), at: engine.light_frame() };
  }
});
