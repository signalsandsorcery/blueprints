// Work that is there again when a page is loaded again. A page whose app.js names keepInAddress() has this part.
//
// The work is a short text after the # of the page's address. So a reload brings it back, a bookmark keeps it, and a link shows it to
// somebody else. The browser keeps it too, for the next visit without a link. An address that would be longer than `longest` says only
// that the browser has the work: programs that pass links on cut long ones off.
//
// `key` is its name in the browser's storage. The page gives three functions:
//   write()       the work as text: letters, digits and . _ - only, which every program leaves as they are in a link
//   read(text)    the work that is written there, or null. People cut addresses off and edit them, and a later version of the page
//                 may have written it, so anything can come. If it throws, that is null too
//   onLink(work)  another link was opened in this tab
//
// The page gets `opened`, the work that it was opened with, or null for a page as it comes, and `why`: one line for the person when
// the address was no good, else ''. It calls save() after each change. put() is for a button that copies the link: the address is
// written at once.
function keepInAddress(key, { write, read, onLink, longest = 2000 }) {
  const inBrowser = 'in-this-browser';
  // Storage throws when the browser has switched it off for this page, or when it is full. Then the address still has the work.
  const storage = (kind) => ({
    get(name) { try { return window[kind].getItem(name); } catch { return null; } },
    set(name, text) { try { window[kind].setItem(name, text); } catch { /* see above */ } },
  });
  const browser = storage('localStorage');
  const tab = storage('sessionStorage'); // this tab's own: it is there after a reload, whatever another tab did meanwhile
  const inAddress = () => location.hash.slice(1);
  function good(text) {
    if (!text) return null;
    try {
      const work = read(text);
      return work ? { text, work, why: '' } : null;
    } catch {
      return null;
    }
  }

  // The address is written a moment after the work. If this tab has a newer text for the very address, that one counts.
  function find() {
    const at = inAddress();
    const mine = tab.get(`${key}.at`) === at ? good(tab.get(`${key}.tab`)) : null;
    const linked = mine ?? (at === inBrowser ? null : good(at));
    if (linked) return linked;
    const last = good(browser.get(key)) ?? { text: '', work: null, why: '' };
    if (!at || (at === inBrowser && last.work)) return last;
    const why = at === inBrowser ? 'The work behind this link was too long for a link. It is in the browser that it was made in.' : 'This link is damaged, or from a later version of this page.';
    return { ...last, why };
  }

  let written = -Infinity;
  let later;
  function put(text = write()) {
    clearTimeout(later);
    written = performance.now();
    const at = text.length > longest ? inBrowser : text;
    try {
      window.history.replaceState(null, '', `#${at}`);
      tab.set(`${key}.at`, at);
    } catch { /* too many changes for this browser: the tab has the text for the address as it was */ }
  }
  function save() {
    const text = write();
    browser.set(key, text);
    tab.set(`${key}.tab`, text);
    tab.set(`${key}.at`, inAddress());
    // Browsers limit how often a page may change its address, and a slider changes the work sixty times a second.
    clearTimeout(later);
    later = setTimeout(put, Math.max(0, written + 350 - performance.now()));
  }

  addEventListener('hashchange', () => {
    if (!inAddress()) return;
    const { work, why } = find();
    if (why) say(`${why} Nothing here has changed.`);
    else onLink(work);
  });
  // The page was loaded again before its address was written: the tab has the work, and the address would show others an older one.
  function open() {
    const found = find();
    if (tab.get(`${key}.at`) === inAddress() && tab.get(`${key}.tab`) === found.text && found.text) put(found.text);
    return found;
  }
  const { work, why } = open();
  return { key, find, open, save, put: () => put(), opened: work, why: why && `${why} The page starts as usual.` };
}

// A row of numbers as such a text: the version of its form, which is 1, the numbers, and a mark worked out from both. An address that
// was cut off in the middle of a number is still a row of numbers, but the mark is another one.
const markOf = (text) => [...text].reduce((sum, letter) => Math.imul(sum ^ letter.charCodeAt(0), 16777619), 2166136261 | 0).toString(36).slice(-4).replace('-', '0');
function numbersToText(numbers) {
  const text = ['1', ...numbers].join('_');
  return `${text}_${markOf(text)}`;
}
// The other way. Null for what is no such row. Whether the numbers mean anything is for the page to say.
function textToNumbers(text) {
  const end = text.lastIndexOf('_');
  const [version, ...numbers] = text.slice(0, end).split('_');
  const whole = version === '1' && numbers.length && text.slice(end + 1) === markOf(text.slice(0, end));
  return whole && numbers.every((number) => /^-?\d{1,16}(\.\d{1,20})?(e-\d{1,3})?$/.test(number)) ? numbers.map(Number) : null;
}
