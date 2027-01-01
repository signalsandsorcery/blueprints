// Whether every control of every page can be reached, on a phone, on a tablet and enlarged fourfold.
//
//   node tests/pages-fit.js              all pages that are built, in web/dist/ of blueprints/ and next/
//   node tests/pages-fit.js mixer        only these
//   node tests/pages-fit.js --self-test  pages with one fault each: every one has to be found
//
// It needs Node and Playwright with its WebKit, and Chrome or Playwright's Chromium. NODE_PATH can say where Playwright is. It reads
// where things are and takes no pictures. It presses nothing but an #example button, and a page that asks for a microphone gets none.
//
// A page is red if its script stops, if it has no controls, if a list or a grid in it stays empty, if it is wider than the screen, if
// a control lies outside its frame, or if two controls lie on each other. The program ends with 1 if one page is red.
'use strict';
const fs = require('fs');
const http = require('http');
const path = require('path');
const { chromium, webkit } = require('playwright');

const ROOT = path.join(__dirname, '..');
const STAND_IN = path.join(ROOT, 'crates/blueprint-web/page/stand-in.js');
// Phones, a tablet, and a screen of 1280 by 1024 on which somebody enlarged the page to 400 %.
const SIZES = [[320, 640], [390, 844], [768, 1024], [320, 256]];
const BROWSERS = { Chrome: () => chromium.launch({ channel: 'chrome', args: ['--mute-audio'] }).catch(() => chromium.launch({ args: ['--mute-audio'] })), WebKit: () => webkit.launch() };

// Runs in the page, and gives a line for each fault.
function faults() {
  const wrong = [];
  const style = (element) => getComputedStyle(element);
  const say = (element) => `${element.tagName.toLowerCase()}${element.id ? `#${element.id}` : ''} "${(element.ariaLabel || element.labels?.[0]?.textContent || element.textContent || '').trim().slice(0, 24)}"`;
  const above = function* (element) { for (let at = element; at && at !== document.body; at = at.parentElement) yield at; };
  // What scrolls by itself may hold more than it shows, and what sticks to the screen may lie over the rest.
  const scroller = (element) => [...above(element.parentElement)].find((at) => /auto|scroll/.test(style(at).overflowX) && at.scrollWidth > at.clientWidth + 1);
  const sticky = (element) => [...above(element)].find((at) => ['sticky', 'fixed'].includes(style(at).position));

  const seen = (element) => {
    const { width, height } = element.getBoundingClientRect();
    return width > 1 && height > 1 && style(element).visibility === 'visible' && style(element).pointerEvents !== 'none' && !element.closest('[inert]');
  };
  const controls = [...document.querySelectorAll('button, input, select, textarea, summary, a[href], [role=slider], [role=button], [role=gridcell][tabindex]')]
    .filter(seen).map((element) => ({ element, scroller: scroller(element), sticky: sticky(element) }));
  if (!controls.length) wrong.push('there are no controls');

  // The page's script fills these. One that is empty is a script that did not get there.
  for (const list of document.querySelectorAll('[role=grid], [role=list], [role=listbox], [role=tablist], [role=radiogroup], [role=toolbar], [role=group]')) {
    if (!list.childElementCount && !list.closest('[hidden]')) wrong.push(`nothing is in ${say(list)}`);
  }

  const screen = document.documentElement.clientWidth;
  if (document.documentElement.scrollWidth > screen) wrong.push(`the page is ${document.documentElement.scrollWidth - screen} px wider than the screen`);
  const frame = document.querySelector('.machine, main');
  for (const { element, scroller } of controls) {
    if (scroller) continue;
    const { left, right } = element.getBoundingClientRect();
    const around = frame?.contains(element) ? frame.getBoundingClientRect() : { left: 0, right: screen };
    const [from, to] = [Math.max(0, around.left), Math.min(screen, around.right)];
    if (left < from - 1 || right > to + 1) wrong.push(`${say(element)} reaches from ${left.toFixed()} to ${right.toFixed()}, and the frame from ${from.toFixed()} to ${to.toFixed()}`);
  }

  // A link that goes over two lines has a box for each of them.
  const overlap = (a, b) => [...a.getClientRects()].some((x) => [...b.getClientRects()].some((y) => Math.min(x.right, y.right) - Math.max(x.left, y.left) > 3 && Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > 3));
  controls.forEach((a, n) => controls.slice(n + 1).forEach((b) => {
    if (a.sticky !== b.sticky || a.scroller !== b.scroller || a.element.contains(b.element) || b.element.contains(a.element)) return;
    if (overlap(a.element, b.element)) wrong.push(`${say(a.element)} and ${say(b.element)} lie on each other`);
  }));
  return wrong;
}

// Every page as { name, html }, looked at in both browsers and all sizes. Gives { name, browser, size, wrong } for each red look.
async function look(pages) {
  const server = http.createServer((request, response) => {
    const page = pages.find(({ name }) => `/${name}` === request.url);
    response.writeHead(page ? 200 : 404, { 'content-type': 'text/html' }).end(page?.html());
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const red = [];
  for (const [browserName, launch] of Object.entries(BROWSERS)) {
    const browser = await launch();
    for (const { name } of pages) {
      for (const [width, height] of SIZES) {
        const page = await browser.newPage({ viewport: { width, height }, hasTouch: true, isMobile: true });
        await page.addInitScript({ path: STAND_IN });
        const wrong = [];
        page.on('pageerror', (error) => wrong.push(`its script stopped: ${error.message}`));
        await page.goto(`http://localhost:${server.address().port}/${name}`);
        await page.waitForTimeout(900);
        await page.evaluate(() => { for (const more of document.querySelectorAll('details')) more.open = true; });
        // A page that shows what a file has in it begins empty.
        if (await page.locator('button#example').count()) {
          await page.locator('button#example').click();
          await page.waitForTimeout(700);
        }
        wrong.push(...await page.evaluate(faults));
        if (wrong.length) red.push({ name, browser: browserName, size: `${width} by ${height}`, wrong });
        await page.close();
      }
    }
    await browser.close();
  }
  server.close();
  return red;
}

function built() {
  const pages = [];
  for (const folder of ['blueprints', 'next']) {
    for (const app of fs.readdirSync(path.join(ROOT, folder)).sort()) {
      const dist = path.join(ROOT, folder, app, 'web/dist');
      if (!fs.existsSync(dist)) continue;
      for (const file of fs.readdirSync(dist)) {
        if (file.endsWith('.html') && file !== 'test.html') pages.push({ name: file.slice(0, -5), html: () => fs.readFileSync(path.join(dist, file)) });
      }
    }
  }
  return pages;
}

// One fault in each page but the first. Both browsers have to find it and say what it is.
async function selfTest() {
  const good = { button: '<button>Play</button> <button>Stop</button>', grid: '<div role="grid" id="grid"></div>', script: 'document.querySelector("#grid").append(document.createElement("b"));', more: '' };
  const broken = {
    good: {},
    'no-grid': { script: '', says: 'nothing is in div#grid' },
    'script-error': { script: `${good.script} bindNothing();`, says: 'its script stopped' },
    'no-controls': { button: '', says: 'there are no controls' },
    outside: { says: 'button "Volume" reaches from', more: '<button style="position: relative; left: 310px">Volume</button>' },
    'on-each-other': { says: 'lie on each other', more: '<button>Undo</button><button style="margin-left: -20px">Redo</button>' },
    'too-wide': { says: 'wider than the screen', more: '<div style="width: 900px">a long line</div>' },
  };
  const pages = Object.entries(broken).map(([name, fault]) => {
    const page = { ...good, ...fault };
    return { name, html: () => `<!doctype html><meta name="viewport" content="width=device-width"><main>${page.button} ${page.grid} ${page.more}</main><script>${page.script}</script>` };
  });
  const red = await look(pages);
  const missed = Object.entries(broken).filter(([name, { says }]) => {
    const found = red.filter((one) => one.name === name);
    return says ? !Object.keys(BROWSERS).every((browser) => found.some((one) => one.browser === browser && one.wrong.some((line) => line.includes(says)))) : found.length;
  }).map(([name]) => name);
  console.log(missed.length ? `FAILED: wrong about ${missed.join(', ')}` : `ALL PASSED: ${pages.length - 1} faults found, and none in the good page`);
  return missed.length === 0;
}

async function main(names) {
  if (names[0] === '--self-test') return selfTest();
  const pages = built().filter(({ name }) => !names.length || names.includes(name));
  const missing = names.filter((name) => !pages.some((page) => page.name === name));
  if (missing.length || !pages.length) {
    console.log(`Not built: ${missing.join(', ') || 'any page'}. "cargo run --release -p drum-machine-web" builds one.`);
    return false;
  }
  const red = await look(pages);
  for (const { name, browser, size, wrong } of red) {
    console.log(`RED  ${name}, ${browser}, ${size}`);
    for (const line of wrong.slice(0, 8)) console.log(`     ${line}`);
    if (wrong.length > 8) console.log(`     and ${wrong.length - 8} more`);
  }
  console.log(`${pages.length} pages, ${pages.length * SIZES.length * Object.keys(BROWSERS).length} looks, ${red.length ? `${red.length} RED` : 'ALL PASSED'}`);
  return red.length === 0;
}

main(process.argv.slice(2)).then((passed) => { process.exitCode = passed ? 0 : 1; });
