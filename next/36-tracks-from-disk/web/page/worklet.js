registerProcessor('engine', class extends EngineProcessor {
  about(engine) {
    return { at: engine.place() };
  }

  // What the page sends:
  //   { track: { size, head } }          a file: its length and its first bytes, with the header
  //   { complete: [muted] }              that was the last one
  //   { piece: { track, from, bytes } }  what was asked for by { want }
  //   { jump }, { play }, { mute: [track, muted] }
  change(engine, { track, complete, piece, jump, play, mute }) {
    if (track) return engine.track(track.size, this.land(track.head));
    if (piece) return engine.arrived(piece.track, piece.from, this.land(piece.bytes));
    let taken = true;
    if (complete) taken = engine.complete() && complete.every((muted, n) => engine.mute(n, muted));
    if (jump !== undefined) taken = engine.jump(jump) && taken;
    if (mute) taken = engine.mute(...mute) && taken;
    if (play !== undefined) taken = (play ? engine.play() : engine.stop()) && taken;
    return Boolean(taken);
  }

  // Bytes of the page to where the engine reads them.
  land(bytes) {
    new Uint8Array(this.engine.memory.buffer, this.engine.landing(), bytes.byteLength).set(new Uint8Array(bytes));
    return bytes.byteLength;
  }

  // The place is a reading of what has sounded.
  get ahead() {
    return false;
  }

  process(inputs, outputs) {
    super.process(inputs, outputs);
    const { engine } = this;
    // The page is the only one that can read a file. (`from` would mean to the shared part that steps are taken back.)
    if (engine.next_want()) {
      this.port.postMessage({ want: engine.want_track(), start: engine.want_from(), bytes: engine.want_bytes() });
    }
    // Ten times a second, also while it stands: how much of each track is there, and how much of it came too late.
    if (currentFrame >= (this.told ?? 0) + sampleRate / 10) {
      this.told = currentFrame;
      const tracks = Array.from({ length: engine.playing_tracks() }, (_, n) => n);
      this.port.postMessage({ ahead: tracks.map((n) => engine.ahead(n)), late: tracks.map((n) => engine.late(n)) });
    }
    return true;
  }
});
