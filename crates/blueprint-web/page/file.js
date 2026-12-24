// Reading a file that a person chose or dropped. A page whose app.js names fileBytes() has this part.
//
// `most` is how many bytes the page takes. The file's size is asked first: arrayBuffer() puts all of it into memory, and by
// then it is too late to say no. The errors are the end of a sentence for a person. The one for the size has `size`.
async function fileBytes(file, most) {
  if (file.size > most) {
    throw Object.assign(new Error(`it has ${file.size} bytes, and the most is ${most}`), { size: file.size });
  }
  try {
    return new Uint8Array(await file.arrayBuffer());
  } catch {
    throw new Error('it cannot be read');
  }
}
