// Runs an engine on the browser's audio thread. Every blueprint's worklet begins with this.
//
// The blueprint's own worklet.js extends it with two functions that give a message from the page to the engine and return
// whether the engine took it: tap(engine, tap) for what is played by hand, and change(engine, message) for all else.
// An engine whose steps are readings of what has sounded, as a meter's, also says so: see `ahead`.
//
// process() is the audio callback. Everything else happens in the constructor or in a message, between two callbacks.
class EngineProcessor extends AudioWorkletProcessor {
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

  // True for an engine that announces its steps ahead and announces them again after a change, as a sequencer does.
  // False for one whose steps are readings of what has sounded: a change takes none of them back.
  get ahead() {
    return true;
  }

  take(message) {
    const { engine } = this;
    let taken;
    if (message.tap) taken = this.tap(engine, message.tap);
    else {
      taken = this.change(engine, message);
      // Steps from this frame on that the page was told of are taken back. They are announced again.
      if (this.ahead) this.port.postMessage({ from: this.lead + engine.light_frame() });
    }
    if (!taken) this.port.postMessage({ refused: true });
  }

  // What else the page wants to know about the step announced last.
  about() {}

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
        this.port.postMessage({ ...this.about(engine), step: engine.light_step(), frame: this.lead + engine.light_frame() });
      }
    }
    return true;
  }
}
