/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources d339b1dee1a7e132b3e2a703f19d7e60f9218b9c126e30ac4a0ac53b81461e85 */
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
const transport = (() => {
/** Where the music is: bar and beat, and the time, in digits that stand still while they count. */
const { oneStyle } = pull;
const STYLE = `
[data-glyphwork="transport"] { display: inline-flex; gap: 1em; contain: layout; font-variant-numeric: tabular-nums; white-space: nowrap; }
[data-glyphwork="transport"] [data-part="place"] { min-width: 6ch; }
[data-glyphwork="transport"] [data-part="time"] { min-width: 5ch; }
[data-glyphwork="transport"] [data-part="time"]:empty { display: none; }
[data-glyphwork="transport"] [data-part="words"] { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
`;
/** Seconds as a clock shows them: "0:07", "12:30", "1:02:03". What has begun but is not over does not count. */
function clockText(seconds) {
    const whole = Math.floor(Math.abs(seconds));
    const [hours, minutes, rest] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60, whole % 60];
    const two = (value) => String(value).padStart(2, "0");
    return `${seconds <= -1 ? "-" : ""}${hours ? `${hours}:${two(minutes)}` : minutes}:${two(rest)}`;
}
/**
 * Makes `host`, an empty element, a display of the place in the music. Font, size and colour are the page's; its parts are
 * `[data-part="place"]` and `[data-part="time"]`. A screen reader reads it when asked, and does not count along.
 */
function bindTransport(host, options = {}) {
    const { label = "Position", format = ({ bar, beat }, time) => `bar ${bar}, beat ${beat}${time && `, ${time}`}` } = options;
    const page = host.ownerDocument;
    oneStyle(page, "transport", STYLE);
    host.dataset.glyphwork = "transport";
    const attributes = { role: "timer", "aria-live": "off", "aria-label": label };
    for (const [name, value] of Object.entries(attributes))
        host.setAttribute(name, value);
    const parts = ["place", "time", "words"].map((name) => {
        const part = page.createElement("span");
        part.dataset.part = name;
        if (name !== "words")
            part.setAttribute("aria-hidden", "true");
        return part;
    });
    host.replaceChildren(...parts);
    const shown = ["", "", ""];
    return {
        show(place) {
            const time = place.seconds === undefined ? "" : clockText(place.seconds);
            const digits = `${place.bar}.${place.beat}`;
            if (digits === shown[0] && time === shown[1])
                return;
            [digits, time, format(place, time)].forEach((text, i) => {
                if (text !== shown[i])
                    parts[i].textContent = shown[i] = text;
            });
        },
        remove() {
            host.replaceChildren();
            delete host.dataset.glyphwork;
            for (const name of Object.keys(attributes))
                host.removeAttribute(name);
        },
    };
}
return { clockText, bindTransport };
})();
return { ...scale, ...transport };
})());
