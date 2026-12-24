/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 238e633f808d261c0fd8b0e8f974d1ead2b160319c8cf6cb32fa723b85d4a6de */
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
const waveform = (() => {
/** A view of a recording: its wave, a stretch that a hand marks, and a play head. */
const STILL_PX = 6;
const [MOUSE, FINGER] = [8, 24];
const COLOURS = { line: "#aab7c6", played: "", stretch: "#8db4ee", head: "#ffb765", pointer: "#ffffff66" };
/**
 * Makes `host` a view of a wave. Its colours are style properties of the host: `--wave-line`, `--wave-stretch`, `--wave-head`,
 * `--wave-pointer`, and `--wave-played` if what lies before the head has one of its own. The ground is the host's own background.
 */
function bindWaveform(host, on, options) {
    const { label, format, bar = 0 } = options;
    const page = host.ownerDocument;
    const window = page.defaultView;
    const canvas = page.createElement("canvas");
    Object.assign(canvas.style, { display: "block", width: "100%", height: "100%" });
    canvas.setAttribute("aria-hidden", "true");
    // A finger that goes up or down scrolls the page. The browser then takes the finger away, and nothing has happened.
    host.style.touchAction = "pan-y";
    host.style.userSelect = host.style.webkitUserSelect = "none";
    host.tabIndex = 0;
    host.setAttribute("role", "slider");
    host.setAttribute("aria-label", label);
    host.append(canvas);
    let wave = null;
    let view = [0, 1];
    let marked = null;
    let head = null;
    let pointer = null; // where the mouse is, in pixels
    const xOf = (frame, width) => ((frame - view[0]) / (view[1] - view[0])) * width;
    const inside = (frame) => Math.min(wave.frames, Math.max(0, Math.round(frame)));
    // ───────────── drawing ─────────────
    /** The wave does not change while it plays, so it is drawn once in each colour, on a canvas of its own. */
    let drawn = { key: "", pictures: new Map() };
    const picture = (colour, width, height, dense) => {
        const key = [...view, width, height].join();
        if (drawn.key !== key)
            drawn = { key, pictures: new Map() };
        const already = drawn.pictures.get(colour);
        if (already)
            return already;
        const made = page.createElement("canvas");
        [made.width, made.height] = [width, height];
        drawWave(made.getContext("2d"), colour, width, height, dense);
        drawn.pictures.set(colour, made);
        return made;
    };
    function drawWave(pen, colour, width, height, dense) {
        const { frames, peaks, top = 1 } = wave;
        const y = (sample) => height / 2 - (Math.min(top, Math.max(-top, sample)) / top) * (height / 2 - dense);
        pen.fillStyle = pen.strokeStyle = colour;
        const [from, to] = [Math.max(0, Math.floor(view[0])), Math.min(frames, Math.ceil(view[1]))];
        const [left, right] = [xOf(from, width), xOf(to, width)];
        const wide = bar ? Math.max(1, Math.round(bar * dense)) : 1;
        const each = bar ? wide + Math.max(1, Math.round(wide / 2)) : 1;
        const columns = Math.floor((right - left) / each);
        if (to <= from || columns < 1)
            return;
        if (to - from < columns) {
            // So close that each sample has more than a column: a line through them.
            const samples = peaks.call(wave, from, to, to - from);
            pen.lineWidth = 1.5 * dense;
            pen.lineJoin = "round";
            pen.beginPath();
            for (let n = 0; n < to - from; n += 1)
                pen.lineTo(xOf(from + n + 0.5, width), y(samples[2 * n]));
            pen.stroke();
            return;
        }
        const values = peaks.call(wave, from, to, columns);
        for (let n = 0; n < columns; n += 1) {
            const [low, high] = [y(values[2 * n]), y(values[2 * n + 1])];
            const tall = Math.max(wide, dense, low - high);
            pen.fillRect(left + n * each, (low + high - tall) / 2, wide, tall);
        }
    }
    let due = 0;
    const paint = () => {
        due || (due = window.requestAnimationFrame(() => {
            due = 0;
            draw();
        }));
    };
    function draw() {
        const dense = window.devicePixelRatio || 1;
        const [width, height] = [Math.round(host.clientWidth * dense), Math.round(host.clientHeight * dense)];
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
        // Each time, so that the page can change them while it plays.
        const style = window.getComputedStyle(host);
        const colour = (name) => style.getPropertyValue(`--wave-${name}`).trim() || COLOURS[name];
        const thin = Math.max(1, Math.round(dense));
        if (marked) {
            const [from, to] = [xOf(marked[0], width), xOf(marked[1], width)];
            pen.fillStyle = colour("stretch");
            pen.globalAlpha = 0.2;
            pen.fillRect(from, 0, to - from, height);
            pen.globalAlpha = 1;
            for (const edge of [from, to - 2 * thin])
                pen.fillRect(edge, 0, 2 * thin, height);
        }
        const at = head === null ? 0 : Math.round(Math.min(width, Math.max(0, xOf(head, width))));
        const played = colour("played") ? at : 0;
        if (played > 0)
            pen.drawImage(picture(colour("played"), width, height, dense), 0, 0, played, height, 0, 0, played, height);
        if (played < width)
            pen.drawImage(picture(colour("line"), width, height, dense), played, 0, width - played, height, played, 0, width - played, height);
        if (pointer !== null) {
            pen.fillStyle = colour("pointer");
            pen.fillRect(Math.round(pointer * dense), 0, thin, height);
        }
        if (head !== null && head >= view[0] && head <= view[1]) {
            pen.fillStyle = colour("head");
            pen.fillRect(Math.min(width - 2 * thin, Math.max(0, at - thin)), 0, 2 * thin, height);
        }
    }
    const watch = new window.ResizeObserver(paint);
    watch.observe(host);
    // ───────────── what is said ─────────────
    const say = (name, value) => { if (host.getAttribute(name) !== value)
        host.setAttribute(name, value); };
    const tell = () => {
        const text = wave ? format(head ?? 0) + (marked ? `, marked from ${format(marked[0])} to ${format(marked[1])}` : "") : "empty";
        if (host.getAttribute("aria-valuetext") === text)
            return;
        say("aria-valuetext", text);
        say("aria-valuemin", "0");
        say("aria-valuemax", String(wave?.frames ?? 0));
        say("aria-valuenow", String(Math.round(head ?? 0)));
    };
    tell();
    let hold = null;
    const pixel = (event) => event.clientX - host.getBoundingClientRect().left;
    const frameAt = (x) => view[0] + (x / Math.max(1, host.clientWidth)) * (view[1] - view[0]);
    /** The edge of the stretch that is under the hand: 0, 1, or -1 for none. */
    const edgeAt = (x, reach) => {
        if (!marked || !on.stretch)
            return -1;
        const far = marked.map((frame) => Math.abs(xOf(frame, host.clientWidth) - x));
        const near = far[1] <= far[0] ? 1 : 0;
        return far[near] <= reach ? near : -1;
    };
    const reachOf = (event) => (event.pointerType === "mouse" ? MOUSE : FINGER);
    const between = (a, b) => (a < b ? [a, b] : [b, a]);
    const down = (event) => {
        if (event.button || hold || !wave?.frames)
            return;
        const x = pixel(event);
        const edge = edgeAt(x, reachOf(event));
        host.setPointerCapture(event.pointerId);
        const from = edge < 0 ? inside(frameAt(x)) : marked[1 - edge];
        hold = { finger: event.pointerId, x, from, off: edge < 0 ? 0 : marked[edge] - frameAt(x), edge: edge >= 0, moved: false };
    };
    const move = (event) => {
        const x = pixel(event);
        if (event.pointerType === "mouse") {
            pointer = x;
            host.style.cursor = hold?.edge || edgeAt(x, MOUSE) >= 0 ? "ew-resize" : "";
            paint();
        }
        if (hold?.finger !== event.pointerId || !on.stretch || !wave)
            return;
        if (!hold.moved && Math.abs(x - hold.x) < STILL_PX)
            return;
        hold.moved = true;
        on.stretch(between(hold.from, inside(frameAt(x) + hold.off)));
    };
    const up = (event) => {
        if (hold?.finger !== event.pointerId)
            return;
        const { moved } = hold;
        hold = null;
        if (event.type !== "pointerup") {
            if (moved)
                on.cancel?.();
        }
        else if (moved)
            on.drop?.();
        else if (wave)
            on.seek(inside(frameAt(pixel(event))));
    };
    const leave = () => { pointer = null; paint(); };
    /** The browser asks before the first move whether the page may scroll: not with an edge under the finger. */
    const touch = (event) => {
        if (event.cancelable && event.touches.length === 1 && edgeAt(pixel(event.touches[0]), FINGER) >= 0)
            event.preventDefault();
    };
    // ───────────── keys ─────────────
    /** The end that stays while Shift and the arrows move the other one, and the stretch that they have made. */
    let anchor = null;
    const keydown = (event) => {
        if (event.ctrlKey || event.metaKey || event.altKey || !wave?.frames)
            return;
        const { step } = wave;
        const by = { ArrowLeft: -step, ArrowRight: step, PageDown: -10 * step, PageUp: 10 * step }[event.key];
        const end = { Home: 0, End: wave.frames }[event.key];
        if (event.key === "Escape") {
            if (hold) {
                const { moved } = hold;
                hold = null;
                if (moved)
                    on.cancel?.();
            }
            else if (marked && on.stretch) {
                anchor = null;
                on.stretch(null);
                on.drop?.();
            }
            else
                return;
        }
        else if (by === undefined && end === undefined)
            return;
        else if (event.shiftKey && on.stretch) {
            anchor ?? (anchor = { from: inside(head ?? 0), to: inside(head ?? 0) });
            anchor.to = inside(end ?? anchor.to + by);
            on.stretch(anchor.from === anchor.to ? null : between(anchor.from, anchor.to));
            on.drop?.();
        }
        else {
            anchor = null;
            on.seek(inside(end ?? (head ?? 0) + by));
        }
        event.preventDefault();
        event.stopPropagation();
    };
    const keyup = (event) => { if (event.key === "Shift")
        anchor = null; };
    const blur = () => { anchor = null; };
    const listeners = [
        ["pointerdown", down], ["pointermove", move], ["pointerup", up], ["pointercancel", up], ["lostpointercapture", up], ["pointerleave", leave],
        ["touchstart", touch], ["keydown", keydown], ["keyup", keyup], ["blur", blur],
    ];
    for (const [name, listener] of listeners)
        host.addEventListener(name, listener, { passive: false });
    return {
        show(next) {
            if (next !== wave) {
                view = [0, next?.frames || 1];
                hold = anchor = null; // the hand was on the one before
            }
            wave = next;
            drawn.key = "";
            tell();
            paint();
        },
        look(from, to) { if (to > from)
            view = [from, to]; paint(); },
        mark(stretch) { marked = stretch; tell(); paint(); },
        playhead(frame) { head = frame; tell(); paint(); },
        remove() {
            watch.disconnect();
            window.cancelAnimationFrame(due);
            for (const [name, listener] of listeners)
                host.removeEventListener(name, listener);
            canvas.remove();
        },
    };
}
return { bindWaveform };
})();
return { ...scale, ...waveform };
})());
