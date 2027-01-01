// What the proof of a page that calls keepSteps() gets with it.
//
// `changes` are [name, what a person does], and `state()` says as text what the page has, on its controls and in its numbers.
async function checkSteps(steps, changes, state) {
  const kept = steps.swap();
  const seen = [state()];
  for (const [, change] of changes) {
    await change();
    seen.push(state());
  }
  const names = steps.past.map(({ name }) => name);
  check('each change is one step with a name', names.join() === changes.map(([name]) => name).join() && seen.every((one, n) => !n || one !== seen[n - 1]), names.join(', '));
  let wrong = 0;
  for (let n = changes.length - 1; n >= 0; n--) {
    if ($('undo').title !== changes[n][0]) wrong += 1;
    $('undo').click();
    if (state() !== seen[n]) wrong += 1;
  }
  check('Undo goes back through all of them, one by one', !wrong && $('undo').disabled && !$('redo').disabled, `${changes.length} steps, ${wrong} wrong`);
  wrong = 0;
  for (let n = 1; n <= changes.length; n++) {
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    if (state() !== seen[n]) wrong += 1;
  }
  check('and Redo forward again, with the keys too', !wrong && $('redo').disabled, `${wrong} wrong`);
  $('undo').click();
  await changes[0][1]();
  const lost = $('redo').disabled || state() === seen.at(-2);
  while (steps.past.length) steps.undo();
  check('a new change ends what could be done again', lost && state() === seen[0], state() === seen[0] ? 'back at the beginning' : state().slice(0, 120));
  // No more than 200 are kept. The text of the state is a step of its own here, which goes nowhere.
  steps.swap({ past: Array.from({ length: 200 }, (_, n) => ({ state: steps.now(), name: `step ${n}` })), future: [] });
  await changes[0][1]();
  check('it keeps 200 of them', steps.past.length === 200 && steps.past[0].name === 'step 1', `${steps.past.length}, the oldest is ${steps.past[0].name}`);
  $('undo').click();
  steps.swap(kept);
  say('');
}
