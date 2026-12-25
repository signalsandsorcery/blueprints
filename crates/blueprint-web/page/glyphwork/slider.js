/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 7c03177fe475574c5e7c4af97c7b757283553ee1f3cb0120c2b99b2049211676 */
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
return { ...scale, ...slider };
})());
