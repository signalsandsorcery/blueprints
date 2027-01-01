// The song on the audio thread. The page sends a file that its worker made, and the engine takes one only while nothing sounds.
// Reading it takes longer than a block lasts, so the page puts the context to rest meanwhile: see give() in app.js.
class SongProcessor extends EngineProcessor {
  // A report is made when its sound is: a change takes none back.
  get ahead() {
    return false;
  }

  tap() {
    return false;
  }

  change(engine, { song, version, hush, play, scene, run }) {
    if (run !== undefined) this.run = run;
    if (song) {
      // The same one can come twice: before the first block, and again when the page is told that the sound is there.
      const read = version === this.version || this.load(song, version);
      this.port.postMessage({ from: Infinity, version }); // it is there, and no report is taken back
      return read;
    }
    if (hush) {
      engine.stop();
      if (!this.sounds) this.port.postMessage({ from: Infinity, silent: true });
      return true;
    }
    if (play === false) {
      engine.stop();
      return true;
    }
    return this.go(scene);
  }

  // From a scene on, or with null from the beginning. The order may leave a scene out.
  go(scene) {
    const taken = (scene !== null && this.engine.go(scene)) || this.engine.play();
    this.sounds ||= taken;
    return taken;
  }

  load(song, version) {
    const { engine } = this;
    const at = engine.room(song.length);
    if (at) new Uint8Array(engine.memory.buffer, at, song.length).set(song);
    if (!engine.load()) return false;
    this.version = version;
    return true;
  }

  about(engine) {
    const { version, run } = this;
    const what = engine.what();
    if (what === 2) {
      this.sounds = false;
      this.port.postMessage({ from: Infinity, silent: true });
    }
    return { version, run, what, scene: engine.scene(), place: engine.place(), frames: engine.number() };
  }
}
registerProcessor('engine', SongProcessor);
