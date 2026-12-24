// Runs the drum machine engine on the browser's audio thread.
//
// process() is the audio callback. Everything else happens in the constructor or in a message, between two callbacks.
class DrumMachineProcessor extends AudioWorkletProcessor {
  constructor({ processorOptions: { wasm, first = [] } }) {
    super();
    // The engine asks the browser for nothing, so the module has no imports.
    this.engine = new WebAssembly.Instance(new WebAssembly.Module(wasm)).exports;
    if (!this.engine.start(sampleRate)) throw new Error(`The engine cannot run at ${sampleRate} Hz`);
    this.look();
    this.rendered = 0; // frames, as the engine counts them
    this.lead = 0; // how far the context's count is ahead of that
    for (const message of first) this.take(message);
    this.port.onmessage = ({ data }) => this.take(data);
  }

  // Views of the engine's output. They are made again only when its memory has grown, which a message can cause.
  look() {
    const { memory, output } = this.engine;
    this.block = 128;
    this.memory = memory.buffer;
    this.left = new Float32Array(this.memory, output(0), this.block);
    this.right = new Float32Array(this.memory, output(1), this.block);
  }

  take({ pattern, play, tap }) {
    const { engine } = this;
    let taken = true;
    if (pattern) {
      pattern.steps.forEach((row, pad) => row.forEach((value, step) => engine.set_step(pad, step, value)));
      taken = engine.apply(pattern.meter === '7/8', pattern.tempo * 1000, pattern.swing);
    }
    if (play === true) taken = engine.play() && taken;
    if (play === false) taken = engine.stop() && taken;
    if (tap) engine.tap(tap.pad, tap.value);
    // Steps from this frame on that the page was told of are taken back. They are announced again.
    if (pattern || play !== undefined) this.port.postMessage({ from: this.lead + engine.light_frame() });
    if (!taken) this.port.postMessage({ refused: true });
  }

  process(_, [[left, right]]) {
    const { engine, block } = this;
    for (let done = 0; done < left.length; done += block) {
      // Taken again each time: the context goes on counting while a node is not connected and is not asked for frames.
      this.lead = currentFrame + done - this.rendered;
      engine.render(block);
      if (this.memory !== engine.memory.buffer) this.look();
      left.set(this.left, done);
      right?.set(this.right, done);
      this.rendered += block;
      // One message for each step, not for each block.
      while (engine.next_light()) {
        this.port.postMessage({ step: engine.light_step(), frame: this.lead + engine.light_frame() });
      }
    }
    return true;
  }
}
registerProcessor('drum-machine', DrumMachineProcessor);
