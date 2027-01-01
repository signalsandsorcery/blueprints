/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 75e1abd80242c7f84d17d0266948bae3520680a98ecd991fe1030bae9dbc8a87 */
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
const wave_picture = (() => {
/** How a wave is drawn: the same for the view that a hand works in and for the picture. */
/** Draws the frames in view. It clears nothing. */
function drawWave(of, pen, { view, colour, width, height, dense, bar }) {
    const x = (frame) => ((frame - view[0]) / (view[1] - view[0])) * width;
    const { frames, peaks, top = 1, channels = 1 } = of;
    pen.fillStyle = pen.strokeStyle = colour;
    const [from, to] = [Math.max(0, Math.floor(view[0])), Math.min(frames, Math.ceil(view[1]))];
    // On whole dots: a column between two of them is smeared over both, and paler.
    const [left, right] = [Math.round(x(from)), Math.round(x(to))];
    const wide = bar ? Math.max(1, Math.round(bar * dense)) : 1;
    const each = bar ? wide + Math.max(1, Math.round(wide / 2)) : 1;
    const columns = Math.floor((right - left) / each);
    if (to <= from || columns < 1)
        return;
    const lane = height / channels;
    for (let channel = 0; channel < channels; channel += 1) {
        const y = (sample) => lane * (channel + 0.5) - (Math.min(top, Math.max(-top, sample)) / top) * (lane / 2 - dense);
        if (to - from < columns) {
            // So close that each sample has more than a column: a line through them.
            const samples = peaks.call(of, from, to, to - from, channel);
            pen.lineWidth = 1.5 * dense;
            pen.lineJoin = "round";
            pen.beginPath();
            for (let n = 0; n < to - from; n += 1)
                pen.lineTo(x(from + n + 0.5), y(samples[2 * n]));
            pen.stroke();
            // And a dot for each when there is room.
            const apart = (right - left) / (to - from);
            if (apart > 5 * dense)
                for (let n = 0; n < to - from; n += 1) {
                    pen.beginPath();
                    pen.arc(x(from + n + 0.5), y(samples[2 * n]), Math.min(apart / 5, 3 * dense), 0, 2 * Math.PI);
                    pen.fill();
                }
            continue;
        }
        const values = peaks.call(of, from, to, columns, channel);
        for (let n = 0; n < columns; n += 1) {
            const [low, high] = [y(values[2 * n]), y(values[2 * n + 1])];
            const tall = Math.max(wide, dense, low - high);
            pen.fillRect(left + n * each, (low + high - tall) / 2, wide, tall);
        }
    }
}
return { drawWave };
})();
const waveform_display = (() => {
/** A picture of a recording: its wave and nothing else, for a list, a card or a track. A hand cannot do anything with it. */
const { drawWave } = wave_picture;
/** Makes `canvas` a picture of a wave. Its size comes from the page's style, its colour is the style property `--wave-line`. It takes no focus and no key. */
function bindWaveformDisplay(canvas, options = {}) {
    const { label, bar = 0 } = options;
    const window = canvas.ownerDocument.defaultView;
    const given = [];
    const say = (name, value) => { canvas.setAttribute(name, value); given.push(name); };
    if (label) {
        say("role", "img");
        say("aria-label", label);
    }
    else if (!canvas.getAttribute("aria-label") && !canvas.getAttribute("aria-labelledby"))
        say("aria-hidden", "true");
    let wave = null;
    let view = [0, 1];
    let due = 0;
    const draw = () => {
        due = 0;
        const dense = window.devicePixelRatio || 1;
        const [width, height] = [Math.round(canvas.clientWidth * dense), Math.round(canvas.clientHeight * dense)];
        if (!width || !height)
            return;
        if (canvas.width !== width)
            canvas.width = width;
        if (canvas.height !== height)
            canvas.height = height;
        const pen = canvas.getContext("2d");
        pen.clearRect(0, 0, width, height);
        if (!wave?.frames)
            return;
        const colour = window.getComputedStyle(canvas).getPropertyValue("--wave-line").trim() || "#aab7c6";
        drawWave(wave, pen, { view, colour, width, height, dense, bar });
    };
    const paint = () => { due || (due = window.requestAnimationFrame(draw)); };
    const watch = new window.ResizeObserver(paint);
    watch.observe(canvas);
    return {
        show(next) {
            if (next !== wave)
                view = [0, next?.frames || 1];
            wave = next;
            paint();
        },
        look(from, to) { if (to > from)
            view = [from, to]; paint(); },
        refresh: paint,
        remove() {
            watch.disconnect();
            window.cancelAnimationFrame(due);
            for (const name of given)
                canvas.removeAttribute(name);
        },
    };
}
return { bindWaveformDisplay };
})();
return { ...scale, ...waveform_display };
})());
