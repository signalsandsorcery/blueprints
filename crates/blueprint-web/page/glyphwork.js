/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 6a6435f8032ce418f83ccdc979cc5965d23f2d8328a0b1032a8ddf0a2815c71d */
var Glyphwork = (() => {
"use strict";
const slider = (() => {
/** Two presses this close in time are one double press. */
const DOUBLE_MS = 350;
/** With a scale the input knows no steps of its own: what an arrow and a Page key move. */
const ARROW = 0.01;
const PAGE = 0.1;
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a slider that writes its value to `output`.
 * How far it is filled is the style property `--fill`, from 0% to 100%, for the track's background.
 */
function bindSlider(input, output, options) {
    const { unit, home, format = String, scale, onInput, onEnd } = options;
    let chosen = false; // since the last end
    const range = () => [Number(input.min || 0), Number(input.max || 100)];
    const [min, max] = range();
    const step = Number(input.step || 1); // not a number for "any"
    let kept = Number(input.value);
    if (scale)
        Object.assign(input, { min: "0", max: "1", step: "0.0001" });
    /** Within the range and on the steps that the input had. */
    const onStep = (value) => {
        const near = step > 0 ? min + Math.round((value - min) / step) * step : value;
        return Number(Math.min(max, Math.max(min, near)).toPrecision(12));
    };
    /** The value at the place where the input is. */
    const read = () => (scale ? onStep(scale.value(Number(input.value))) : Number(input.value));
    const show = (value) => {
        kept = scale ? onStep(value) : value;
        input.value = String(scale ? scale.place(kept) : value);
        // Without a scale the input keeps the value within its range and on its steps.
        if (!scale)
            kept = Number(input.value);
        const [low, high] = range(); // a page may change them
        const place = high > low ? (Number(input.value) - low) / (high - low) : 0;
        input.style.setProperty("--fill", `${100 * place}%`);
        const small = input.ownerDocument.createElement("small");
        small.textContent = unit;
        output.replaceChildren(`${format(kept)} `, small);
        input.setAttribute("aria-valuetext", `${format(kept)} ${unit}`);
    };
    const choose = (value) => {
        show(value);
        chosen = true;
        onInput(kept);
    };
    const end = () => {
        if (!chosen)
            return;
        chosen = false;
        onEnd?.(kept);
    };
    input.addEventListener("input", () => {
        // The input stays where the hand is, also between two steps of the value.
        const hand = input.value;
        if (!scale || read() !== kept)
            choose(read());
        if (scale)
            input.value = hand;
    });
    // The browser says "change" when the hand lets go, and not when the scrolling page took the finger away.
    input.addEventListener("change", end);
    input.addEventListener("pointercancel", end);
    if (scale) {
        input.addEventListener("keydown", (event) => {
            const way = { ArrowRight: ARROW, ArrowUp: ARROW, ArrowLeft: -ARROW, ArrowDown: -ARROW, PageUp: PAGE, PageDown: -PAGE }[event.key];
            if (!way || event.ctrlKey || event.metaKey || event.altKey)
                return;
            event.preventDefault();
            const next = onStep(scale.value(Math.min(1, Math.max(0, scale.place(kept) + way))));
            // At least one step, where the steps are wider than the way.
            const to = next === kept ? onStep(kept + Math.sign(way) * (step || 0)) : next;
            if (to === kept)
                return;
            choose(to);
            end();
        });
    }
    if (home !== undefined) {
        // By pointers and not by "dblclick" or "click": a finger on a range input makes neither. A press that dragged is no press.
        const never = { at: -Infinity, x: 0, y: 0 };
        let last = never;
        let down = { x: 0, y: 0 };
        const near = (a, b, way) => Math.abs(a.x - b.x) < way && Math.abs(a.y - b.y) < way;
        input.addEventListener("pointerdown", (event) => { down = { x: event.clientX, y: event.clientY }; });
        input.addEventListener("pointerup", (event) => {
            const up = { at: event.timeStamp, x: event.clientX, y: event.clientY };
            const still = near(up, down, 6);
            const again = still && up.at - last.at < DOUBLE_MS && near(up, last, 24);
            last = again || !still ? never : up;
            if (!again)
                return;
            choose(home);
            end();
        });
    }
    show(kept);
    return { show };
}
return { bindSlider };
})();
const keyboard = (() => {
/** Piano keys for a mouse, several fingers and the computer's keyboard. They say which key goes down and up, and light up from outside. */
const isBlack = (key) => [1, 3, 6, 8, 10].includes(key % 12);
/** By where a letter lies and not by what it writes, so that it is the same on every keyboard. */
const LETTERS = ["KeyA", "KeyW", "KeyS", "KeyE", "KeyD", "KeyF", "KeyT", "KeyG", "KeyY", "KeyH", "KeyU", "KeyJ", "KeyK", "KeyO", "KeyL", "KeyP", "Semicolon"];
const NAMES = ["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B"];
const LETTER_VELOCITY = 100;
/** Where each key lies: `left` and `width` in white keys from the left. Black keys are drawn over the white ones. */
function keyLayout(low, high) {
    const from = isBlack(low) ? low - 1 : low;
    const to = isBlack(high) ? high + 1 : high;
    const keys = [];
    let whites = 0;
    for (let key = from; key <= to; key += 1) {
        const black = isBlack(key);
        keys.push(black ? { key, black, left: whites - 0.3, width: 0.6 } : { key, black, left: whites, width: 1 });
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
 * if they do not all fit then, a strip above them moves along. The keys are `b` elements with the classes `black`, `down` and
 * `lit`; any rule of the page's own style comes before the ones here.
 */
function bindKeyboard(element, options) {
    const { onDown, onUp, letters = true } = options;
    const page = element.ownerDocument;
    const window = page.defaultView;
    const layout = keyLayout(options.low, options.high);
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
    const hold = (hand, key, velocity = LETTER_VELOCITY) => {
        const was = holds.get(hand);
        if (was === (key ?? undefined))
            return;
        holds.delete(hand);
        if (was !== undefined && !heldBy(was)) {
            drawn.get(was).classList.remove("down");
            onUp(was);
        }
        if (key === null)
            return;
        const already = heldBy(key);
        holds.set(hand, key);
        if (already)
            return;
        drawn.get(key).classList.add("down");
        onDown(key, velocity);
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
            hold(`finger ${event.pointerId}`, at.key, at.velocity);
    };
    const move = (event) => {
        if (!keys.hasPointerCapture(event.pointerId))
            return;
        const at = under(event);
        hold(`finger ${event.pointerId}`, at && at.key, at?.velocity);
    };
    const up = (event) => hold(`finger ${event.pointerId}`, null);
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
    const reveal = (key) => {
        const { offsetLeft, offsetWidth } = drawn.get(key);
        if (offsetLeft < view.scrollLeft || offsetLeft + offsetWidth > view.scrollLeft + view.clientWidth)
            view.scrollLeft = offsetLeft + offsetWidth / 2 - view.clientWidth / 2;
        along();
    };
    // ───────────── the computer's keys ─────────────
    /** The C that the letter A plays, and the key the arrows chose. */
    const middle = Math.min(Math.max(60, first), last);
    let base = Math.ceil(first / 12) * 12;
    while (base + 12 <= middle)
        base += 12;
    let chosen = middle;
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
        hold(event.code, base + at);
    };
    const keyup = (event) => { hold(event.code, null); };
    /** On the keyboard itself: arrows and Enter, for who does not see it. */
    const choose = (event) => {
        const step = { ArrowLeft: -1, ArrowRight: 1, ArrowDown: -12, ArrowUp: 12 }[event.key];
        if (step) {
            if (drawn.has(chosen + step))
                chosen += step;
            spoken.textContent = `${NAMES[chosen % 12]} ${Math.floor(chosen / 12) - 1}`;
            reveal(chosen);
            if (holds.has("Enter"))
                hold("Enter", chosen);
        }
        else if (event.key === "Enter") {
            if (!event.repeat)
                hold("Enter", chosen);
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
const scale = (() => {
/** Equal ways are equal ratios, as the ear hears frequency: from 20 to 20000 the middle is 632. Both ends are above 0. */
function ratioScale(low, high) {
    const all = Math.log(high / low);
    return { place: (value) => Math.log(value / low) / all, value: (place) => low * Math.exp(place * all) };
}
return { ratioScale };
})();
const knob = (() => {
/**
 * A knob: the same range input as the slider's, drawn round and turned by dragging up and down.
 * Keys, the double press, the text beside it and what a screen reader says are the slider's.
 */
const { bindSlider } = slider;
/** So many pixels of dragging are the whole way from one end to the other; ten times as many with Shift. */
const WAY = 200;
const FINE = 0.1;
const KNOB = 'input[data-glyphwork="knob"][data-glyphwork]';
const STYLE = `
${KNOB} {
  appearance: none; -webkit-appearance: none; box-sizing: border-box; margin: 0; padding: 0; border: 0; border-radius: 50%;
  width: var(--knob-size, 56px); height: var(--knob-size, 56px); touch-action: none; cursor: ns-resize;
  background:
    conic-gradient(from 221.4deg, transparent calc(var(--fill) * 0.75), var(--knob-mark, #f4f6f8) 0 calc(var(--fill) * 0.75 + 2%), transparent 0),
    radial-gradient(closest-side, var(--knob-body, #333a43) 76%, transparent 78%),
    conic-gradient(from 225deg, var(--knob-fill, #78b9c4) calc(var(--fill) * 0.75), var(--knob-track, #55606c) 0 75%, transparent 0);
}
${KNOB}::-webkit-slider-runnable-track { appearance: none; -webkit-appearance: none; background: none; border: 0; }
${KNOB}::-webkit-slider-thumb { appearance: none; -webkit-appearance: none; width: 0; height: 0; opacity: 0; }
${KNOB}::-moz-range-track, ${KNOB}::-moz-range-progress { background: none; border: 0; }
${KNOB}::-moz-range-thumb { width: 0; height: 0; opacity: 0; }
`;
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a knob. The call is the slider's, so that one can take
 * the other's place. Its look is in the style properties `--knob-size` (56px), `--knob-fill`, `--knob-track`, `--knob-body` and `--knob-mark`.
 */
function bindKnob(input, output, options) {
    const page = input.ownerDocument;
    if (!page.querySelector("style[data-glyphwork=knob]")) {
        const style = page.createElement("style");
        style.dataset.glyphwork = "knob";
        style.textContent = STYLE;
        page.head.append(style);
    }
    input.dataset.glyphwork = "knob";
    const slider = bindSlider(input, output, options);
    /** The finger that turns, where it was last, and where it has turned the knob to, between the steps too. */
    let hand = null;
    const say = (what) => { input.dispatchEvent(new Event(what, { bubbles: true })); };
    input.addEventListener("pointerdown", (event) => {
        if (event.button || hand)
            return;
        input.focus({ preventScroll: true });
        input.setPointerCapture(event.pointerId);
        hand = { id: event.pointerId, y: event.clientY, at: Number(input.value), turned: false };
    });
    input.addEventListener("pointermove", (event) => {
        if (hand?.id !== event.pointerId)
            return;
        const [min, max, was] = [Number(input.min || 0), Number(input.max || 100), input.value];
        const way = ((hand.y - event.clientY) / WAY) * (event.shiftKey ? FINE : 1);
        hand.y = event.clientY;
        hand.at = Math.min(max, Math.max(min, hand.at + way * (max - min)));
        input.value = String(hand.at);
        if (input.value === was)
            return;
        hand.turned = true;
        say("input");
    });
    const release = (event) => {
        if (hand?.id !== event.pointerId)
            return;
        const { turned } = hand;
        hand = null;
        if (turned)
            say("change");
    };
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"])
        input.addEventListener(type, release);
    // Otherwise the browser moves the input itself, to where it was pressed.
    for (const type of ["mousedown", "touchstart"])
        input.addEventListener(type, (event) => event.preventDefault(), { passive: false });
    return slider;
}
return { bindKnob };
})();
const line = (() => {
/** Draws values as one line from left to right: a wave, or a filter's curve. */
/**
 * Makes `canvas` a view of one line. Its size comes from the page's style, and it is sharp on dense screens. The colours are the
 * style properties `--line` and `--line-grid`. What it shows is for the eye only: give the canvas a label that says it in words.
 */
function bindLine(canvas, options) {
    const { low, high, zero, marks = [] } = options;
    const window = canvas.ownerDocument.defaultView;
    const pen = canvas.getContext("2d");
    let last = null;
    let waits = false;
    const draw = () => {
        waits = false;
        const dense = window.devicePixelRatio || 1;
        const [width, height] = [Math.round(canvas.clientWidth * dense), Math.round(canvas.clientHeight * dense)];
        if (!width || !height)
            return;
        if (canvas.width !== width)
            canvas.width = width;
        if (canvas.height !== height)
            canvas.height = height;
        const style = window.getComputedStyle(canvas);
        const colour = (name, other) => style.getPropertyValue(name).trim() || other;
        const thick = 2 * dense;
        /** Half a line's width stays free, so that the highest value is not cut. */
        const y = (value) => {
            const place = (Math.min(high, Math.max(low, value)) - low) / (high - low);
            return height - thick / 2 - place * (height - thick);
        };
        pen.clearRect(0, 0, width, height);
        pen.fillStyle = colour("--line-grid", "#55606c");
        const thin = Math.max(1, Math.round(dense));
        for (const mark of marks)
            pen.fillRect(Math.round(mark * (width - thin)), 0, thin, height);
        if (zero !== undefined)
            pen.fillRect(0, Math.round(y(zero) - thin / 2), width, thin);
        if (!last?.length)
            return;
        pen.strokeStyle = colour("--line", "#78b9c4");
        pen.lineWidth = thick;
        pen.lineJoin = "round";
        pen.beginPath();
        let joined = false;
        last.forEach((value, i) => {
            // Silence in decibels is -Infinity and lies at the lower edge. What is no number leaves a hole.
            if (Number.isNaN(value)) {
                joined = false;
                return;
            }
            const x = last.length > 1 ? (i * width) / (last.length - 1) : 0;
            if (joined)
                pen.lineTo(x, y(value));
            else
                pen.moveTo(x, y(value));
            joined = true;
        });
        pen.stroke();
    };
    /** However often it is asked, it draws once for each picture of the screen. */
    const ask = () => {
        if (waits)
            return;
        waits = true;
        window.requestAnimationFrame(draw);
    };
    new window.ResizeObserver(ask).observe(canvas);
    ask();
    return {
        show(values) {
            if (last?.length !== values.length)
                last = new Float32Array(values.length);
            last.set(values);
            ask();
        },
    };
}
return { bindLine };
})();
const index = (() => {
/**
 * Glyphwork: generic audio UI primitives — data in, intentions out.
 * Zero engine state, zero external dependencies; runs in Browser, Electron, and Tauri v2.
 */
/** Returns true if `stem` is audibly active given all `stems` (solo overrides mute). */
function isStemAudiblyActive(stem, allStems) {
    const anySolo = allStems.some((s) => s.soloed);
    return anySolo ? stem.soloed : !stem.muted;
}
/** Resolves visual status for an interactive `Wayfinder` trigger pad. */
function triggerPadStatus(themeId, activeTheme, pendingTheme) {
    if (pendingTheme === themeId)
        return "pending";
    if (activeTheme === themeId)
        return "active";
    return "idle";
}
/** Downsamples mono `samples` into `bucketCount` min/max peak buckets for `WaveformView`. */
function downsamplePeaks(samples, bucketCount) {
    const count = Math.max(0, Math.floor(bucketCount));
    if (count === 0 || samples.length === 0)
        return [];
    const buckets = new Array(count);
    const step = samples.length / count;
    for (let b = 0; b < count; b++) {
        const start = Math.floor(b * step);
        const end = Math.max(start + 1, Math.min(samples.length, Math.floor((b + 1) * step)));
        let min = Infinity;
        let max = -Infinity;
        for (let i = start; i < end; i++) {
            const v = samples[i];
            if (Number.isFinite(v)) {
                if (v < min)
                    min = v;
                if (v > max)
                    max = v;
            }
        }
        buckets[b] = min <= max ? { min, max } : { min: 0, max: 0 };
    }
    return buckets;
}
/** Converts linear amplitude to dBFS (clamped at -100 dBFS). */
function linearToDbfs(linear) {
    if (!Number.isFinite(linear) || linear <= 1e-5)
        return -100;
    return Math.max(-100, 20 * Math.log10(linear));
}
/** Normalizes dBFS in [-60, 0] to a 0..1 meter bar fill ratio. */
function meterFillRatio(linear, floorDb = -60) {
    const db = linearToDbfs(linear);
    if (db <= floorDb)
        return 0;
    if (db >= 0)
        return 1;
    return (db - floorDb) / -floorDb;
}
/**
 * Formats musical transport position as `BAR.BEAT @ BPM` for transport displays.
 */
function formatTransport(state) {
    return `${state.bar}.${state.beat} @ ${state.bpm.toFixed(1)} BPM`;
}
return { ...slider, ...keyboard, ...scale, ...knob, ...line, isStemAudiblyActive, triggerPadStatus, downsamplePeaks, linearToDbfs, meterFillRatio, formatTransport };
})();
return index;
})();
