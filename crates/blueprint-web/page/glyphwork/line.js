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
    let gone = false;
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
    const sizes = new window.ResizeObserver(ask);
    sizes.observe(canvas);
    ask();
    return {
        show(values) {
            if (gone)
                return;
            if (last?.length !== values.length)
                last = new Float32Array(values.length);
            last.set(values);
            ask();
        },
        remove() {
            gone = true;
            sizes.disconnect();
        },
    };
}
return { bindLine };
})();
return { ...scale, ...line };
})());
