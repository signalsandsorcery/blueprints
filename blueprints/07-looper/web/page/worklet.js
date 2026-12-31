registerProcessor('engine', class extends EngineProcessor {
  // The reports of this engine are about what it has just done: a press takes none of them back.
  get ahead() {
    return false;
  }

  // What is played by hand: { down: [sound, id, pad, velocity] } or { up: [sound, id] }.
  tap(engine, { down, up }) {
    return Boolean(down ? engine.down(...down) : engine.up(...up));
  }

  // What the page sends. Everything is as in src/lib.rs:
  //   { tempo }                 a tempo
  //   { play }                  true is Play, false is Stop
  //   { press: [kind, bars] }   the other buttons
  //   { mix: [[level, mute]] }  for each layer
  //   { beat }                  whether the beat is heard
  //   { copy: [layer, from] }   a piece of a layer, from a frame on: it is sent back
  change(engine, { tempo, play, press, mix, beat, copy }) {
    let taken = true;
    if (copy) this.copy(engine, ...copy);
    if (tempo !== undefined) taken = engine.tempo(tempo) && taken;
    if (play !== undefined) taken = engine.press(play ? 0 : 1, 0) && taken;
    if (press) taken = engine.press(...press) && taken;
    if (beat !== undefined) taken = engine.beat(beat) && taken;
    mix?.forEach(([level, mute], layer) => { taken = engine.level(layer, level) && engine.mute(layer, mute) && taken; });
    return Boolean(taken);
  }

  // A layer is on this thread alone. The page asks for it piece by piece, so that no block of sound is late.
  copy(engine, layer, from) {
    const count = engine.tape_piece(layer, from);
    // The views are made after the call, which can move the memory.
    const sides = [0, 1].map((side) => new Float32Array(engine.memory.buffer, engine.tape_side(side), count).slice());
    this.port.postMessage({ of: [layer, from], tape: engine.tape(layer), bars: engine.tape_bars(layer), begins: engine.tape_begins(layer), frames: engine.tape_frames(layer), sides }, sides.map(({ buffer }) => buffer));
  }

  // With each sixteenth comes the picture of the layer that is being recorded, as far as it is drawn.
  about(engine) {
    const [what, layer, number] = [engine.what(), engine.layer(), engine.number()];
    if (what === 4) this.records = layer;
    let wave;
    if (this.records >= 0 && (what === 1 || what === 5)) {
      wave = { of: this.records, columns: new Float32Array(engine.memory.buffer, engine.picture(this.records), engine.columns()).slice() };
    }
    if ((what === 5 && layer === this.records) || what === 6 || what === 9 || what === 11) this.records = -1;
    return { what, layer, number, wave };
  }
});
