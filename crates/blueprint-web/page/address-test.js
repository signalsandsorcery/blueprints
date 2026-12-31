// What the proof of a page that calls keepInAddress() gets with it.
//
// `keep` is what the page got from it, `write` the function that it gave it, `work` a change as a person makes one, and `broken` are
// texts that this page must not take, each whole in its form. What is cut off or of another version is made here. In the end the page
// has the work that `work` made.
async function checkAddress(keep, write, work, broken) {
  const names = [[localStorage, keep.key], [sessionStorage, `${keep.key}.tab`], [sessionStorage, `${keep.key}.at`]];
  const forget = () => names.forEach(([store, name]) => store.removeItem(name));
  const go = (hash) => window.history.replaceState(null, '', `#${hash}`);
  const soon = async (ready) => { for (let n = 0; n < 200 && !ready(); n++) await sleep(10); return ready(); };
  const status = () => $('status').textContent;

  const was = write();
  await work();
  const text = write();
  check('a page that is loaded again at once has the last change', text !== was && keep.find().text === text, `${text.length} characters`);
  const there = await soon(() => location.hash === `#${text}`);
  // As a reload finds it when it comes before the address is written: the tab's text is newer than the address.
  sessionStorage.setItem(`${keep.key}.at`, was);
  go(was);
  const again = keep.open();
  check('loaded again before the address was written, the address has the last change too', again.text === text && location.hash === `#${text}`, location.hash.slice(0, 80));
  forget();
  const alone = keep.find();
  check('the address alone has the work, for somebody else too', there && alone.text === text && !alone.why && !/[^\w.-]/.test(text), location.hash.slice(0, 80));
  const asked = !dispatchEvent(new Event('beforeunload', { cancelable: true }));
  check('so leaving the page asks nothing', !asked, asked ? 'it asks' : 'no question');

  // Nothing here may throw, and each is said. With the browser's own copy that one is opened, and without it the page as it comes.
  const wrong = [];
  broken = ['1', `2${text.slice(1)}`, text.slice(0, text.length / 2), 'in-this-browser', '%', '%E0%A4%A', '__proto__', 'x'.repeat(100000), ...broken];
  // A row of numbers has its mark, so nothing can be missing from it or be there twice.
  if (textToNumbers(text)) broken.unshift(text.slice(0, -1), text.slice(1), `${text}${text}`, text.replace(/_\d/, '_'));
  for (const bad of broken) {
    go(bad);
    forget();
    const none = keep.find();
    localStorage.setItem(keep.key, text);
    const own = keep.find();
    const here = bad === 'in-this-browser';
    if (none.work || !none.why || own.text !== text || Boolean(own.why) === here) wrong.push(bad.slice(0, 40));
  }
  localStorage.setItem(keep.key, broken[0]);
  go('');
  const spoiled = keep.find();
  check('a damaged address or one from a later version is refused in one line, and the page starts as usual', !wrong.length && !spoiled.work && !spoiled.why, `${broken.length} kinds, ${wrong.length} wrong ${wrong.join(' ')}`);

  // Links that are opened in this tab.
  go(text);
  location.hash = `#${broken.at(-1)}`;
  const said = await soon(() => /Nothing here has changed/.test(status()));
  check('a bad link opened in this tab changes nothing, and the page says so', said && write() === text, status());
  location.hash = `#${was}`;
  const first = await soon(() => write() === was);
  await sleep(500); // its address is written by then
  location.hash = `#${text}`;
  check('a good one is opened', first && await soon(() => write() === text), `${was.length} and ${text.length} characters`);
}
