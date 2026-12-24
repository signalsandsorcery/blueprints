registerProcessor('engine', class extends EngineProcessor {
  // By hand: a chord of a key, or one piano key.
  tap(engine, { pitch, scale, sevenths, degree, key }) {
    return key === undefined ? engine.press_chord(pitch, scale, sevenths, degree) : engine.press_key(key);
  }

  change(engine, { song, play }) {
    if (play !== undefined) return play ? engine.play() : engine.stop();
    song.bars.forEach(({ degree, meter }, at) => engine.set_bar(at, degree, meter));
    engine.set_key(song.pitch, song.scale, song.sevenths);
    return engine.apply(song.bars.length, song.tempo, song.chords, song.clicks);
  }
});
