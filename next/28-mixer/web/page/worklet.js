registerProcessor('engine', class extends EngineProcessor {
  // Nothing on a mixer is played by hand.
  tap() {
    return false;
  }

  // The steps of this engine are readings of the meters, of what has sounded: a change takes none of them back. If it
  // did, the meters would stand still under a hand on a fader, which sends more messages than there are readings.
  get ahead() {
    return false;
  }

  // What the page sends:
  //   { sound }                  the next of the eight tracks, as a Float32Array that the page's own instance made
  //   { strips, master }         where every knob stands: for each track [level, pan, echo, room, insert, mute, solo]
  //   { play: true or false }
  //   {}                         nothing new. Send it a few times a second while it plays
  // After each of them the engine sends on what the hands have set and gives back the memory of effects that have
  // gone. That may ask for memory, so it happens here, between two callbacks, and never in one.
  change(engine, { sound, strips, master, play }) {
    let taken = true;
    if (sound) {
      const room = sound.length === engine.sound_frames() ? engine.sound_room() : 0;
      // The view is made after the call: the room is new memory, and the old view of the memory is empty then.
      if (room) new Float32Array(engine.memory.buffer, room, sound.length).set(sound);
      taken = Boolean(room && engine.arrived());
    }
    if (strips) {
      strips.forEach((strip, track) => engine.strip(track, ...strip));
      engine.apply(master);
    }
    if (play !== undefined) taken = Boolean(play ? engine.play() : engine.stop());
    engine.tend();
    return taken;
  }

  // With each reading: every meter, and where in the loop it is. For each track and then the master four numbers:
  // the peaks left and right since the last reading, and the averages left and right. 1 is full level.
  about(engine) {
    return { meters: Array.from(new Float32Array(engine.memory.buffer, engine.meters(), 36)), place: engine.place() };
  }
});
