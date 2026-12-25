/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources c2f9d68af92a2b1d19cc862d77d2deeb206e646ab65346878742b8b4bb102b58 */
var Glyphwork = Object.assign(Glyphwork || {}, (() => {
"use strict";
const scale = (() => {
/** Equal ways are equal ratios, as the ear hears frequency: from 20 to 20000 the middle is 632. Both ends are above 0. */
function ratioScale(low, high) {
    const all = Math.log(high / low);
    return { place: (value) => Math.log(value / low) / all, value: (place) => low * Math.exp(place * all) };
}
return { ratioScale };
})();
const keyboard = (() => {
/** Piano keys for a mouse, several fingers and the computer's keyboard. They say which key goes down and up, and light up from outside. */
const isBlack = (key) => [1, 3, 6, 8, 10].includes(key % 12);
/** By where a letter lies and not by what it writes, so that it is the same on every keyboard. */
const LETTERS = ["KeyA", "KeyW", "KeyS", "KeyE", "KeyD", "KeyF", "KeyT", "KeyG", "KeyY", "KeyH", "KeyU", "KeyJ", "KeyK", "KeyO", "KeyL", "KeyP", "Semicolon"];
const NAMES = ["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B"];
const LETTER_VELOCITY = 100;
/** A key's name as it is spoken. The octave belongs to the letter: C♭ 4 is the key below C 4, and B♯ 3 is C 4 itself. */
function spokenName(key, label) {
    const name = label || NAMES[key % 12];
    const over = key % 12 === 11 && /^C[♭b]/.test(name) ? 1 : key % 12 === 0 && /^B[♯#]/.test(name) ? -1 : 0;
    return `${name.replace(/♭/g, " flat").replace(/[♯#]/g, " sharp")} ${Math.floor(key / 12) - 1 + over}`;
}
/** Where each key lies: `left` and `width` in white keys from the left. Black keys are drawn over the white ones. */
function keyLayout(low, high, blackWidth = 0.6) {
    const from = isBlack(low) ? low - 1 : low;
    const to = isBlack(high) ? high + 1 : high;
    const keys = [];
    let whites = 0;
    for (let key = from; key <= to; key += 1) {
        const black = isBlack(key);
        keys.push(black ? { key, black, left: whites - blackWidth / 2, width: blackWidth } : { key, black, left: whites, width: 1 });
        if (!black)
            whites += 1;
    }
    return keys;
}
const STYLE = `
:where([data-glyphwork="keyboard"]) { display: flex; flex-direction: column; height: 110px; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
:where([data-glyphwork="keyboard"] .strip) { flex: none; height: 28px; touch-action: none; cursor: grab; border-radius: 6px; background: #0003; position: relative; margin-bottom: 4px; }
:where([data-glyphwork="keyboard"] .strip[hidden]) { display: none; }
:where([data-glyphwork="keyboard"] .strip i) { position: absolute; inset: 9px auto; height: 10px; border-radius: 5px; background: #929ba6; }
:where([data-glyphwork="keyboard"] .view) { flex: 1; min-height: 0; overflow: hidden; }
:where([data-glyphwork="keyboard"] .keys) { position: relative; height: 100%; touch-action: none; }
:where([data-glyphwork="keyboard"] .keys b) { position: absolute; top: 0; height: 100%; box-sizing: border-box; border: 1px solid #22272e; border-radius: 0 0 5px 5px; background: #d5dade; color: #22272e; font: 11px sans-serif; display: flex; align-items: flex-end; justify-content: center; padding-bottom: 4px; }
:where([data-glyphwork="keyboard"] .keys b.black) { height: 62%; z-index: 1; background: #22272e; }
:where([data-glyphwork="keyboard"] .keys b.lit) { background: #78b9c4; }
:where([data-glyphwork="keyboard"] .keys b.down) { background: #ffb765; }
`;
/**
 * Fills `element` with the keys from `low` to `high`. They are as wide as it, but no white key is narrower than `--key-min`, 40px;
 * if they do not all fit then, a strip above them moves along. The keys are `b` elements with the classes `black`, `down`, `lit` and
 * `marked`; any rule of the page's own style comes before the ones here.
 */
function bindKeyboard(element, options) {
    const { onDown, onUp, letters = true, markedAs } = options;
    const page = element.ownerDocument;
    const window = page.defaultView;
    const layout = keyLayout(options.low, options.high, options.blackWidth);
    const whites = layout.filter(({ black }) => !black).length;
    const [first, last] = [layout[0].key, layout[layout.length - 1].key];
    const make = (tag, name, into) => {
        const made = page.createElement(tag);
        made.className = name;
        into.append(made);
        return made;
    };
    element.dataset.glyphwork = "keyboard";
    const style = make("style", "", element);
    style.textContent = STYLE;
    const strip = make("div", "strip", element);
    const thumb = make("i", "", strip);
    strip.setAttribute("aria-hidden", "true");
    const view = make("div", "view", element);
    const keys = make("div", "keys", view);
    const drawn = new Map(layout.map(({ key, black, left, width }) => {
        const made = make("b", black ? "black" : "white", keys);
        made.style.left = `${(100 * left) / whites}%`;
        made.style.width = `${(100 * width) / whites}%`;
        if (key % 12 === 0)
            made.textContent = `C${key / 12 - 1}`;
        made.setAttribute("aria-hidden", "true");
        return [key, made];
    }));
    element.tabIndex = 0;
    element.setAttribute("role", "application");
    element.setAttribute("aria-roledescription", "piano keyboard");
    if (!element.hasAttribute("aria-label"))
        element.setAttribute("aria-label", "Piano keys. The arrow keys choose a key, Enter plays it");
    const spoken = make("span", "", element);
    spoken.setAttribute("aria-live", "polite");
    Object.assign(spoken.style, { position: "absolute", width: "1px", height: "1px", overflow: "hidden", clipPath: "inset(50%)" });
    // ───────────── what sounds ─────────────
    /** Which key each finger, letter or Enter holds. Two may hold the same one: it goes up with the last. */
    const holds = new Map();
    const heldBy = (key) => [...holds.values()].includes(key);
    const hold = (hand, key, event, velocity = LETTER_VELOCITY) => {
        const was = holds.get(hand);
        if (was === (key ?? undefined))
            return;
        holds.delete(hand);
        if (was !== undefined && !heldBy(was)) {
            drawn.get(was).classList.remove("down");
            onUp(was, event);
        }
        if (key === null)
            return;
        const already = heldBy(key);
        holds.set(hand, key);
        if (already)
            return;
        drawn.get(key).classList.add("down");
        onDown(key, velocity, event);
    };
    const letGo = () => { for (const hand of [...holds.keys()])
        hold(hand, null); };
    // ───────────── hands ─────────────
    const under = (event) => {
        const box = keys.getBoundingClientRect();
        const [x, y] = [((event.clientX - box.left) / box.width) * whites, (event.clientY - box.top) / box.height];
        // A finger that slid off the keys holds none.
        if (y < 0 || y > 1)
            return null;
        const over = layout.filter(({ left, width }) => x >= left && x < left + width);
        const black = drawn.get(over.find((one) => one.black)?.key ?? -1);
        const tall = black ? black.offsetHeight / box.height : 0;
        const hit = black && y < tall ? over.find((one) => one.black) : over.find((one) => !one.black);
        if (!hit)
            return null;
        const deep = Math.min(1, y / (hit.black ? tall : 1));
        return { key: hit.key, velocity: Math.round(50 + 77 * deep) };
    };
    const down = (event) => {
        if (event.button)
            return;
        // Every finger tells the keys where it goes, wherever it goes.
        keys.setPointerCapture(event.pointerId);
        const at = under(event);
        if (at)
            hold(`finger ${event.pointerId}`, at.key, event, at.velocity);
    };
    const move = (event) => {
        if (!keys.hasPointerCapture(event.pointerId))
            return;
        const at = under(event);
        hold(`finger ${event.pointerId}`, at && at.key, event, at?.velocity);
    };
    const up = (event) => hold(`finger ${event.pointerId}`, null, event);
    // ───────────── moving along ─────────────
    const measure = () => {
        const least = parseFloat(window.getComputedStyle(element).getPropertyValue("--key-min")) || 40;
        const wide = Math.max(view.clientWidth, whites * least);
        keys.style.width = `${wide}px`;
        strip.hidden = wide <= view.clientWidth;
        along();
    };
    const along = () => {
        const all = keys.offsetWidth || 1;
        thumb.style.left = `${(100 * view.scrollLeft) / all}%`;
        thumb.style.width = `${(100 * view.clientWidth) / all}%`;
    };
    const drag = (event) => {
        if (event.type === "pointerdown")
            strip.setPointerCapture(event.pointerId);
        else if (!strip.hasPointerCapture(event.pointerId))
            return;
        const box = strip.getBoundingClientRect();
        view.scrollLeft = ((event.clientX - box.left) / box.width) * keys.offsetWidth - view.clientWidth / 2;
        along();
    };
    const reveal = (from, to = from) => {
        const [left, right] = [from.offsetLeft, to.offsetLeft + to.offsetWidth];
        if (left < view.scrollLeft || right > view.scrollLeft + view.clientWidth)
            view.scrollLeft = (left + right - view.clientWidth) / 2;
        along();
    };
    // ───────────── the computer's keys ─────────────
    /** The C that the letter A plays, and the key the arrows chose. */
    const middle = Math.min(Math.max(60, first), last);
    let base = Math.ceil(first / 12) * 12;
    while (base + 12 <= middle)
        base += 12;
    let chosen = middle;
    const labels = new Map();
    const typing = (target) => target instanceof window.HTMLElement && target.matches("input:not([type=range]):not([type=checkbox]):not([type=radio]):not([type=button]), textarea, select, [contenteditable]");
    const keydown = (event) => {
        if (event.ctrlKey || event.metaKey || event.altKey || typing(event.target))
            return;
        if (event.code === "KeyZ" || event.code === "KeyX") {
            const next = base + (event.code === "KeyZ" ? -12 : 12);
            // A held letter goes up as the key it went down as.
            if (!event.repeat && next + 12 > first && next <= last)
                base = next;
            return;
        }
        const at = LETTERS.indexOf(event.code);
        if (at < 0 || event.repeat || !drawn.has(base + at))
            return;
        hold(event.code, base + at, event);
    };
    const keyup = (event) => { hold(event.code, null, event); };
    /** On the keyboard itself: arrows and Enter, for who does not see it. */
    const choose = (event) => {
        const step = { ArrowLeft: -1, ArrowRight: 1, ArrowDown: -12, ArrowUp: 12 }[event.key];
        if (step) {
            if (drawn.has(chosen + step))
                chosen += step;
            const key = drawn.get(chosen);
            spoken.textContent = spokenName(chosen, labels.get(chosen)) + (markedAs && key.classList.contains("marked") ? `, ${markedAs}` : "");
            reveal(key);
            if (holds.has("Enter"))
                hold("Enter", chosen, event);
        }
        else if (event.key === "Enter") {
            if (!event.repeat)
                hold("Enter", chosen, event);
        }
        else
            return;
        event.preventDefault();
    };
    const hidden = () => { if (page.hidden)
        letGo(); };
    const listeners = [
        [keys, "pointerdown", down], [keys, "pointermove", move], [keys, "pointerup", up], [keys, "pointercancel", up], [keys, "lostpointercapture", up],
        [strip, "pointerdown", drag], [strip, "pointermove", drag], [element, "keydown", choose], [element, "blur", () => hold("Enter", null)],
        // A key that goes up while the page does not listen would sound for ever.
        [window, "blur", letGo], [page, "visibilitychange", hidden], [page, "keyup", keyup],
    ];
    if (letters)
        listeners.push([page, "keydown", keydown]);
    for (const [target, name, listener] of listeners)
        target.addEventListener(name, listener);
    const watch = new window.ResizeObserver(measure);
    watch.observe(element);
    measure();
    // The middle of the keys is what a narrow screen shows first.
    view.scrollLeft = drawn.get(middle).offsetLeft - view.clientWidth / 4;
    along();
    return {
        show(key, on) { drawn.get(key)?.classList.toggle("lit", on); },
        label(key, text) {
            const made = drawn.get(key);
            if (!made)
                return;
            labels.set(key, text);
            made.textContent = text;
        },
        mark(key, on) { drawn.get(key)?.classList.toggle("marked", on); },
        reveal(key, last = key) {
            const [from, to] = [drawn.get(key), drawn.get(last)];
            if (from && to)
                reveal(from, to);
        },
        remove() {
            letGo();
            watch.disconnect();
            for (const [target, name, listener] of listeners)
                target.removeEventListener(name, listener);
            for (const part of [style, strip, view, spoken])
                part.remove();
        },
    };
}
return { keyLayout, bindKeyboard };
})();
return { ...scale, ...keyboard };
})());
