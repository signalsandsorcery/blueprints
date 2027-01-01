/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 143d3bd99d8bedf0a4b7c4acc968a0df32c55e6b2b06595bf243ba39bb82e25c */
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
const meter = (() => {
const HOLD_MS = 1500;
const LAMP = 4;
/**
 * Makes `canvas` a meter. Its size comes from the page's style, and it is sharp on dense screens. Its colours are the style properties
 * `--meter-average`, `--meter-peak`, `--meter-over` and `--meter-ground`. A press on it puts the lamp out.
 * A screen reader finds the highest peak of now, in decibels.
 */
function bindMeter(canvas, options = {}) {
    const { low = -60, high = 6, scale, inset = LAMP + 2, label } = options;
    const window = canvas.ownerDocument.defaultView;
    const pen = canvas.getContext("2d");
    let now = [];
    let held = [];
    let over = false;
    let waits = false;
    let gone = false;
    canvas.setAttribute?.("role", "meter");
    if (label)
        canvas.setAttribute?.("aria-label", label);
    canvas.setAttribute?.("aria-valuemin", String(low));
    canvas.setAttribute?.("aria-valuemax", String(high));
    canvas.setAttribute?.("aria-valuenow", String(low));
    const place = (linear) => {
        const level = linear > 0 ? 20 * Math.log10(linear) : -Infinity;
        if (level <= low)
            return 0;
        return Math.min(1, scale ? scale.place(level) : (level - low) / (high - low));
    };
    const draw = () => {
        waits = false;
        if (gone)
            return;
        const dense = window.devicePixelRatio || 1;
        const [width, height] = [Math.round(canvas.clientWidth * dense), Math.round(canvas.clientHeight * dense)];
        if (!width || !height)
            return;
        if (canvas.width !== width)
            canvas.width = width;
        if (canvas.height !== height)
            canvas.height = height;
        const style = window.getComputedStyle(canvas);
        const colour = (name, other) => style.getPropertyValue(`--meter-${name}`).trim() || other;
        const [ground, average, peak, red] = [colour("ground", "#0c0e11"), colour("average", "#78b9c4"), colour("peak", "#4a7079"), colour("over", "#ff6b5e")];
        const free = inset * dense;
        const y = (linear) => height - free - place(linear) * (height - 2 * free);
        const at = window.performance.now();
        pen.clearRect(0, 0, width, height);
        const count = Math.max(1, now.length);
        const gap = Math.round(dense);
        const wide = (width - gap * (count - 1)) / count;
        for (let c = 0; c < count; c += 1) {
            const x = c * (wide + gap);
            pen.fillStyle = ground;
            pen.fillRect(x, free, wide, height - 2 * free);
            const { peak: top, rms } = now[c] ?? { peak: 0, rms: 0 };
            for (const [value, paint] of [[top, peak], [rms, average]]) {
                const from = y(value);
                pen.fillStyle = paint;
                pen.fillRect(x, from, wide, height - free - from);
            }
            if (held[c] && held[c].until <= at)
                held[c] = { peak: top, until: at + HOLD_MS };
            if (held[c] && place(held[c].peak) > 0) {
                pen.fillStyle = held[c].peak >= 1 ? red : average;
                pen.fillRect(x, y(held[c].peak), wide, Math.max(1, Math.round(dense)));
            }
        }
        pen.fillStyle = over ? red : ground;
        pen.fillRect(0, 0, width, LAMP * dense);
        // The held lines fall also when no new levels come.
        if (held.some(({ peak: was }, c) => was > (now[c]?.peak ?? 0)))
            ask();
    };
    const ask = () => {
        if (waits)
            return;
        waits = true;
        window.requestAnimationFrame(draw);
    };
    const out = () => { over = false; ask(); };
    canvas.addEventListener("pointerdown", out);
    const sizes = new window.ResizeObserver(ask);
    sizes.observe(canvas);
    ask();
    return {
        show(channels) {
            const at = window.performance.now();
            now = channels.map(({ peak, rms }) => ({ peak, rms }));
            held = now.map(({ peak }, c) => (held[c] && held[c].peak > peak ? held[c] : { peak, until: at + HOLD_MS }));
            over || (over = now.some(({ peak }) => peak >= 1));
            const maxPeak = now.reduce((m, c) => Math.max(m, c.peak), 0);
            const peakDb = maxPeak > 0 ? Math.max(low, Math.min(high, 20 * Math.log10(maxPeak))) : low;
            canvas.setAttribute?.("aria-valuenow", peakDb.toFixed(1));
            ask();
        },
        remove() {
            gone = true;
            sizes.disconnect();
            canvas.removeEventListener("pointerdown", out);
            canvas.removeAttribute?.("role");
            if (label)
                canvas.removeAttribute?.("aria-label");
            canvas.removeAttribute?.("aria-valuemin");
            canvas.removeAttribute?.("aria-valuemax");
            canvas.removeAttribute?.("aria-valuenow");
        },
    };
}
return { bindMeter };
})();
return { ...scale, ...meter };
})());
