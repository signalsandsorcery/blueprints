registerProcessor('engine', class extends EngineProcessor {
  // By hand, and what a hand's time is measured with. None of these changes the round, so no beat is told again.
  //
  // { clock: [frame, ms] }: the browser said that this frame of the context was at the loudspeaker at this time of the page.
  // { offset }: the notes lie this many milliseconds late, by ear.
  // { key, velocity, at }: a key went down at the page's time `at`. Without a velocity it came up.
  // With `along` the key is a tap along the beat: the page is told how far after the beat it lay, and no note is written.
  // A key is what it was when it went down: the last tap comes up after the tapping has ended, and is still no note.
  tap(engine, { clock, offset, key, velocity, at, along }) {
    // The engine counts its own frames, from the first one it rendered.
    if (clock) engine.clock(clock[0] - this.lead, clock[1]);
    if (offset !== undefined) return Boolean(engine.offset(offset));
    if (key === undefined) return true;
    if (velocity) {
      const taken = engine.key_down(key, velocity, at);
      if (taken && along) {
        (this.taps ??= new Set()).add(key);
        this.port.postMessage({ along: engine.after_the_beat(key) });
      }
      return Boolean(taken);
    }
    const tap = Boolean(this.taps?.delete(key));
    if (engine.key_up(key, at) && !tap) {
      this.port.postMessage({ played: [engine.played_start(), engine.played_length(), key, engine.played_velocity()] });
    }
    return true;
  }

  // { play }, or { set: { tempo, beat, notes } }: all that the page's desk has, every time. Only what is different is given on.
  change(engine, { play, set }) {
    if (play !== undefined) return Boolean(play ? engine.play() : engine.stop());
    const { tempo, beat, notes } = set;
    let taken = true;
    if (tempo !== this.tempo) {
      // The engine takes another tempo only while it has no notes: they were played to the old one.
      if (this.notes?.length) taken = this.give(engine, []) && taken;
      taken = Boolean(engine.tempo(tempo)) && taken;
      if (taken) this.tempo = tempo;
    }
    if (beat !== this.beat) {
      taken = Boolean(engine.beat(beat ? 1 : 0)) && taken;
      this.beat = beat;
    }
    const same = this.notes?.length === notes.length && this.notes.every((number, at) => number === notes[at]);
    return same ? taken : this.give(engine, notes) && taken;
  }

  // The notes that sound, five numbers each.
  give(engine, notes) {
    const room = engine.plan_room(notes.length / 5);
    new Float64Array(engine.memory.buffer, room, notes.length).set(notes);
    this.notes = notes;
    return Boolean(engine.plan_set());
  }
});
