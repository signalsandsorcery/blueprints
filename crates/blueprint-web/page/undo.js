// Undo and Redo, 200 steps back, each with its name. A page whose app.js names keepSteps() has this part, and two buttons: #undo and
// #redo. Ctrl or Command with Z and Y, or with Shift and Z, press them.
//
//   now()       what the page has, as a value that nobody changes afterwards
//   go(state)   put that back, on the page and in the engine
//   same(a, b)  whether two of them are the same: then there is nothing to take back
//
// A change that is over at once: `const was = steps.now();`, the change, `steps.step('Its name', was)`. One that a hand makes, with many
// changes on the way: `steps.begin()` before each of them, or `steps.begin(was)` after the first, and `steps.step('Its name')` when the hand lets go. That is one step.
// steps.cancel() is for a hand that lets everything be as it was.
function keepSteps({ now, go, same = (a, b) => a === b }) {
  const most = 200;
  let past = []; // { state, name }: what was there before each step, and what the step was
  let future = [];
  let hand; // { state }: as it was when a hand began

  function show() {
    for (const [id, steps] of [['undo', past], ['redo', future]]) {
      $(id).disabled = !steps.length;
      $(id).title = steps.at(-1)?.name ?? '';
    }
  }
  function step(name, was = hand?.state) {
    hand = undefined;
    if (was === undefined || same(was, now())) return;
    past = [...past, { state: was, name }].slice(-most);
    future = [];
    show();
  }
  function move(from, to, done) {
    hand = undefined;
    const last = from.pop();
    if (!last) return;
    to.push({ state: now(), name: last.name });
    go(last.state);
    say(`${last.name}: ${done}.`);
    show();
  }
  const undo = () => move(past, future, 'taken back');
  const redo = () => move(future, past, 'done again');

  $('undo').onclick = undo;
  $('redo').onclick = redo;
  document.addEventListener('keydown', (event) => {
    const key = event.key.toLowerCase();
    // A field with a number in it has an Undo of its own, for what is typed there.
    if (!(event.ctrlKey || event.metaKey) || event.altKey || !['z', 'y'].includes(key) || event.target.matches?.('[type=number], [type=text]')) return;
    event.preventDefault();
    (key === 'y' || event.shiftKey ? redo : undo)();
  });
  show();
  return {
    now, step, undo, redo,
    begin(was = now()) { hand ??= { state: was }; },
    cancel() {
      const was = hand;
      hand = undefined;
      if (was) go(was.state);
    },
    get past() { return past; },
    get future() { return future; },
    // The steps of another piece of work, as this gave them once, or none. Gives those that were here.
    swap(other = { past: [], future: [] }) {
      const were = { past, future };
      ({ past, future } = other);
      hand = undefined;
      show();
      return were;
    },
  };
}
