// A wave out of the outline of a sound, for Glyphwork's wave and its picture. A page whose app.js names outlinePeaks() has this part.
//
// `outline` has the lowest and the highest sample of every `each` frames: low, high, low, high. What comes back is the same for
// `count` equal parts of the frames between `from` and `to`.
function outlinePeaks(outline, each) {
  const points = outline.length / 2;
  return (from, to, count) => {
    const all = new Float32Array(2 * count);
    const wide = (to - from) / each / count;
    for (let n = 0; n < count; n++) {
      const first = Math.floor(from / each + n * wide);
      const last = Math.min(points, Math.max(first + 1, Math.floor(from / each + (n + 1) * wide)));
      for (let i = first; i < last; i++) {
        all[2 * n] = Math.min(all[2 * n], outline[2 * i]);
        all[2 * n + 1] = Math.max(all[2 * n + 1], outline[2 * i + 1]);
      }
    }
    return all;
  };
}
