// For the tests of a page that reads files: one that says it has 3 GB. Its bytes must never be asked for.
function hugeFile(name) {
  const file = new File(['x'], name);
  Object.defineProperty(file, 'size', { value: 3e9 });
  for (const way of ['arrayBuffer', 'bytes', 'text', 'stream', 'slice']) {
    file[way] = () => {
      file.asked = way;
      throw new Error('its bytes were asked for');
    };
  }
  return file;
}
function checkHuge(file, says) {
  const good = !file.asked && /3000000000 bytes.*( most is | up to )/s.test(says);
  check('a file of 3 GB is refused by its size, and never read', good, file.asked ? `${file.asked}() was called` : says);
}
