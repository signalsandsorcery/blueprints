registerProcessor('engine', class extends EngineProcessor {
  // What the page sends: { plan, params }, the tempo and all curves as numbers, and how many curves these are; { play }, true or false; { hold: [param, value] }, a hand on
  // a knob; { letGo: param }.
  change(engine, { plan, params, play, hold, letGo }) {
    if (play !== undefined) return Boolean(play ? engine.play() : engine.stop());
    if (hold) return Boolean(engine.hold(...hold));
    if (letGo !== undefined) return Boolean(engine.let_go(letGo));
    this.params = params;
    const room = engine.plan_room(plan.length);
    if (!room) return false;
    // The view is made after the call, which can move the memory.
    new Float64Array(engine.memory.buffer, room, plan.length).set(plan);
    return Boolean(engine.apply());
  }

  // About thirty times a second: where it is in the loop, what each parameter is, and which of them a hand holds.
  about(engine) {
    const each = (what) => Array.from({ length: this.params }, (_, n) => engine[what](n));
    return { place: engine.place(), values: each('value'), held: each('held').map(Boolean) };
  }
});
