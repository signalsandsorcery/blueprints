/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources f4d549ac7fc07115b8f955884c31143d532b2ac77f1a8c6cf32c2843b864a7ad */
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
const pull = (() => {
/** What a knob, a fader and a pan control share: a range input that is drawn by its own background and pulled. Not for applications. */
/** With Shift the hand moves the value a tenth as far. */
const FINE = 0.1;
/** Puts a widget's own style into the page, once. */
function oneStyle(page, name, text) {
    if (page.querySelector(`style[data-glyphwork=${name}]`))
        return;
    const style = page.createElement("style");
    style.dataset.glyphwork = name;
    style.textContent = text;
    page.head.append(style);
}
/** Rules that hide what the browser draws of a range input. */
const bareRange = (one) => `
${one} { appearance: none; -webkit-appearance: none; box-sizing: border-box; margin: 0; padding: 0; border: 0; touch-action: none; cursor: ns-resize; }
${one}::-webkit-slider-runnable-track { appearance: none; -webkit-appearance: none; background: none; border: 0; }
${one}::-webkit-slider-thumb { appearance: none; -webkit-appearance: none; width: 0; height: 0; opacity: 0; }
${one}::-moz-range-track, ${one}::-moz-range-progress { background: none; border: 0; }
${one}::-moz-range-thumb { width: 0; height: 0; opacity: 0; }
`;
/**
 * Up is more, or `sideways` right is, and `way()` pixels are the whole way from one end to the other. Nothing jumps to where it is
 * pressed. `settle` may hold a value at a place that is easy to hit; with Shift it is not asked. The input says "input" and "change" as
 * if the browser had moved it.
 */
function pullAlong(input, way, signal, { sideways = false, settle = (at) => at } = {}) {
    /** The finger that pulls, where it was last, and where it has pulled the input to, between the steps too. */
    let hand = null;
    const along = (event) => (sideways ? event.clientX : -event.clientY);
    const say = (what) => { input.dispatchEvent(new Event(what, { bubbles: true })); };
    input.addEventListener("pointerdown", (event) => {
        if (event.button || hand || input.disabled)
            return;
        input.focus({ preventScroll: true });
        input.setPointerCapture(event.pointerId);
        hand = { id: event.pointerId, from: along(event), at: Number(input.value), pulled: false };
    }, { signal });
    input.addEventListener("pointermove", (event) => {
        if (hand?.id !== event.pointerId)
            return;
        const [min, max, was] = [Number(input.min || 0), Number(input.max || 100), input.value];
        const more = ((along(event) - hand.from) / Math.max(1, way())) * (event.shiftKey ? FINE : 1);
        hand.from = along(event);
        hand.at = Math.min(max, Math.max(min, hand.at + more * (max - min)));
        input.value = String(event.shiftKey ? hand.at : settle(hand.at));
        if (input.value === was)
            return;
        hand.pulled = true;
        say("input");
    }, { signal });
    const release = (event) => {
        if (hand?.id !== event.pointerId)
            return;
        const { pulled } = hand;
        hand = null;
        if (pulled)
            say("change");
    };
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"])
        input.addEventListener(type, release, { signal });
    // Otherwise the browser moves the input itself, to where it was pressed. A touch that catches the page while it still
    // scrolls cannot be stopped, and asking for it only fills the console.
    for (const type of ["mousedown", "touchstart"])
        input.addEventListener(type, (event) => { if (event.cancelable)
            event.preventDefault(); }, { passive: false, signal });
}
return { oneStyle, bareRange, pullAlong };
})();
const slider = (() => {
/** Two presses this close in time are one double press. */
const DOUBLE_MS = 350;
/** With a scale the input knows no steps of its own: what an arrow and a Page key move. */
const ARROW = 0.01;
const PAGE = 0.1;
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a slider that writes its value to `output`.
 * How far it is filled is the style property `--fill`, from 0% to 100%, for the track's background, and `--at`, from 0 to 1.
 */
function bindSlider(input, output, options) {
    const { unit, home, format = String, scale, onInput, onEnd } = options;
    let chosen = false; // since the last end
    const stop = new AbortController();
    const listen = { signal: stop.signal };
    const range = () => [Number(input.min || 0), Number(input.max || 100)];
    const [min, max] = range();
    const step = Number(input.step || 1); // not a number for "any"
    let kept = Number(input.value);
    const own = { min: input.min, max: input.max, step: input.step };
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
        input.style.setProperty("--at", String(place));
        const text = format(kept);
        if (unit) {
            const small = input.ownerDocument.createElement("small");
            small.textContent = unit;
            output.replaceChildren(`${text} `, small);
        }
        else
            output.replaceChildren(text);
        input.setAttribute("aria-valuetext", unit ? `${text} ${unit}` : text);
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
    }, listen);
    // The browser says "change" when the hand lets go, and not when the scrolling page took the finger away.
    input.addEventListener("change", end, listen);
    input.addEventListener("pointercancel", end, listen);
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
        }, listen);
    }
    if (home !== undefined) {
        // By pointers and not by "dblclick" or "click": a finger on a range input makes neither. A press that dragged is no press.
        const never = { at: -Infinity, x: 0, y: 0 };
        let last = never;
        let down = { x: 0, y: 0 };
        const near = (a, b, way) => Math.abs(a.x - b.x) < way && Math.abs(a.y - b.y) < way;
        input.addEventListener("pointerdown", (event) => { down = { x: event.clientX, y: event.clientY }; }, listen);
        input.addEventListener("pointerup", (event) => {
            const up = { at: event.timeStamp, x: event.clientX, y: event.clientY };
            const still = near(up, down, 6);
            const again = still && up.at - last.at < DOUBLE_MS && near(up, last, 24);
            last = again || !still ? never : up;
            if (!again)
                return;
            choose(home);
            end();
        }, listen);
    }
    show(kept);
    return {
        show,
        remove() {
            stop.abort();
            Object.assign(input, own, { value: String(kept) });
        },
    };
}
return { bindSlider };
})();
const knob = (() => {
/**
 * A knob: the same range input as the slider's, drawn round and turned by dragging up and down.
 * Keys, the double press, the text beside it and what a screen reader says are the slider's.
 */
const { bareRange, oneStyle, pullAlong } = pull;
const { bindSlider } = slider;
/** So many pixels of dragging are the whole way from one end to the other; ten times as many with Shift. */
const WAY = 200;
const KNOB = 'input[data-glyphwork="knob"][data-glyphwork]';
const STYLE = `${bareRange(KNOB)}
${KNOB} {
  border-radius: 50%; width: var(--knob-size, 56px); height: var(--knob-size, 56px);
  background:
    conic-gradient(from 221.4deg, transparent calc(var(--fill) * 0.75), var(--knob-mark, #f4f6f8) 0 calc(var(--fill) * 0.75 + 2%), transparent 0),
    radial-gradient(closest-side, var(--knob-body, #333a43) 76%, transparent 78%),
    conic-gradient(from 225deg, var(--knob-fill, #78b9c4) calc(var(--fill) * 0.75), var(--knob-track, #55606c) 0 75%, transparent 0);
}
`;
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a knob. The call is the slider's, so that one can take
 * the other's place. Its look is in the style properties `--knob-size` (56px), `--knob-fill`, `--knob-track`, `--knob-body` and `--knob-mark`.
 */
function bindKnob(input, output, options) {
    oneStyle(input.ownerDocument, "knob", STYLE);
    input.dataset.glyphwork = "knob";
    const slider = bindSlider(input, output, options);
    const stop = new AbortController();
    pullAlong(input, () => WAY, stop.signal);
    return {
        show: slider.show,
        remove() {
            stop.abort();
            delete input.dataset.glyphwork;
            slider.remove();
        },
    };
}
return { bindKnob };
})();
return { ...scale, ...slider, ...knob };
})());
