// Files that a person drags onto the page. A page whose app.js names dropFiles() has this part.
//
// `take(files, event)` gets those that were let go, as a list with at least one. `show(true)` is called while files are over the
// page, and `show(false)` when they are gone; a page that gives no `show` has an element #drop, which is seen meanwhile. Only
// files count. Words or a link that a person drags are the browser's business, so they can still be put into a field.
function dropFiles(take, show = (over) => { $('drop').hidden = !over; }) {
  const hasFiles = ({ dataTransfer }) => dataTransfer?.types.includes('Files');
  addEventListener('dragover', (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault(); // or the browser leaves the page for the file
    show(true);
  });
  addEventListener('dragleave', (event) => { if (!event.relatedTarget) show(false); });
  addEventListener('drop', (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    show(false);
    const files = [...event.dataTransfer.files];
    if (files.length) take(files, event);
  });
}
