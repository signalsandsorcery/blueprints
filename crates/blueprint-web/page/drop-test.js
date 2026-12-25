
// For the tests of a page that files can be dragged onto. `showing()` is whether the page shows that they can be let go.
function dragged(type, put) {
  const dataTransfer = new DataTransfer();
  put(dataTransfer.items);
  const event = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer });
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}
const wordsIn = (items) => items.add('a few words', 'text/plain');
const soundIn = (items) => items.add(new File(['ID3 not a sound this page reads'], 'dropped.mp3'));
function checkDragged(showing) {
  const seen = [showing()];
  const words = dragged('dragover', wordsIn);
  seen.push(showing());
  const file = dragged('dragover', soundIn);
  seen.push(showing());
  dragged('dragleave', soundIn);
  seen.push(showing());
  check('the page answers to files that are dragged over it, and not to words', !words && file && `${seen}` === 'false,false,true,false',
    `shown before, for words, for a file, after it left: ${seen.join(', ')}`);
}
// A page with #drop and #status that says which file it cannot read.
async function checkDropped() {
  checkDragged(() => !$('drop').hidden);
  const took = dragged('drop', soundIn);
  const refused = () => /^(?!Reading).*dropped\.mp3/.test($('status').textContent);
  for (let n = 0; n < 250 && !refused(); n++) await new Promise((done) => setTimeout(done, 20));
  check('and it reads one that is let go, and says that it cannot use it', took && $('drop').hidden && refused(), $('status').textContent);
}
