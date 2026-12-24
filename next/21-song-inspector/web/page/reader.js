// ───────────────────────── the reader ─────────────────────────

const bytesOf = (id) => Uint8Array.from(atob(document.getElementById(id).textContent.trim()), (c) => c.charCodeAt(0));

// Runepact in a worker. ask() gives its next answer.
const reader = (() => {
  // A data: address and not a blob: one, which browsers refuse to a page opened from a file.
  const worker = new Worker(`data:text/javascript,${encodeURIComponent(document.getElementById('worker').textContent)}`);
  const waiting = [];
  worker.onmessage = ({ data }) => {
    const { good, bad } = waiting.shift();
    if (data.error === undefined) good(data.said);
    else bad(new Error(data.error));
  };
  worker.onerror = (event) => { for (const { bad } of waiting.splice(0)) bad(new Error(event.message || 'the reader did not start')); };
  const ask = (question) => new Promise((good, bad) => {
    waiting.push({ good, bad });
    worker.postMessage(question);
  });
  const begun = ask({ wasm: bytesOf('engine') });
  return {
    // What the song is, or why it is refused.
    open: async (song) => { await begun; return ask({ song }); },
    // The lowest and the highest sample in each of `points` equal parts of a sound.
    peaks: (clip, points) => ask({ clip, points }),
  };
})();
