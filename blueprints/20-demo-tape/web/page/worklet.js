registerProcessor('engine', class extends EngineProcessor {
  // A report is a reading of what has sounded and come in, so a change takes none of them back.
  get ahead() { return false; }

  // What the page sends: { tempo }; { mix: [chosen, level, pan, beat] }; { play }, true or false; { record: [slot, late], run },
  // where `run` counts the recordings and comes back with each report; { clear: slot }; { take: slot, frames, at, piece, later }, a
  // take in pieces, with `last` in the last one, heard `later` frames later than it was recorded.
  change(engine, message) {
    // Another tempo makes the beat anew, which only an engine at rest does. What comes after it waits with it.
    if (this.held) this.held.push(message);
    else if (message.tempo !== undefined && engine.state()) {
      engine.stop();
      this.held = [message];
    } else return this.now(engine, message);
    return true;
  }

  now(engine, { tempo, mix, play, record, run, clear, take, frames, at, piece, last, later }) {
    if (tempo !== undefined) {
      const taken = engine.tempo(tempo);
      this.look(); // The output has moved.
      if (taken && this.plays) engine.play();
      return Boolean(taken);
    }
    if (mix) return Boolean(engine.mix(...mix));
    if (play !== undefined) {
      this.plays = play;
      return Boolean(play ? engine.play() : engine.stop());
    }
    if (record) {
      this.plays = true;
      this.run = run;
      return Boolean(engine.record(...record));
    }
    if (clear !== undefined) return Boolean(engine.take_clear(clear));
    if (at === 0) this.room = engine.take_room(take, frames);
    if (!this.room) return false;
    new Float32Array(engine.memory.buffer, this.room + 4 * at, piece.length).set(piece);
    return last ? Boolean(engine.take_set_at(take, later)) : true;
  }

  process(inputs, outputs) {
    const { engine } = this;
    // What came in since the last callback, before the engine is asked for the next frames.
    const [heard] = inputs[0] ?? [];
    engine.input_there(heard ? 1 : 0);
    if (heard) new Float32Array(engine.memory.buffer, engine.input(), heard.length).set(heard);
    super.process(inputs, outputs);
    if (this.held && !engine.state()) {
      const { held } = this;
      this.held = undefined;
      for (const message of held) if (!this.change(engine, message)) this.port.postMessage({ refused: true });
    }
    // The engine tells of each beat. The picture moves in between too, thirty times a second. Before the first beat there is none
    // yet: that -1 is not the one that says it has stopped.
    if (engine.light_step() >= 0 && this.rendered >= (this.next ?? 0)) {
      this.next = this.rendered + sampleRate / 30;
      this.port.postMessage({ ...this.about(engine), step: engine.light_step(), frame: this.lead + this.rendered });
    }
    return true;
  }

  // With each report go the samples that a take got since the last one. So nothing big has to be copied at its end.
  about(engine) {
    const from = engine.fresh();
    return {
      place: engine.place(), state: engine.state(), beat: engine.beat(), peak: engine.peak(), lost: engine.lost(), run: this.run,
      downbeat: this.lead + engine.downbeat(), at: engine.fresh_at(),
      samples: from ? new Float32Array(engine.memory.buffer, from, engine.fresh_frames()).slice() : undefined,
    };
  }
});
