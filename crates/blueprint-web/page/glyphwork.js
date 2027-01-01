/* Glyphwork 0.1.0, MIT, https://github.com/signalsandsorcery/glyphwork-audio-ui. Built by scripts/build.mjs from sources 75e1abd80242c7f84d17d0266948bae3520680a98ecd991fe1030bae9dbc8a87 */
var Glyphwork = (() => {
"use strict";
const place = (() => {
/** The place as bar, beat and, when it is not on a beat, how much of one. All count from 1. */
function placeName(tick, { beat, beats }) {
    const whole = Math.floor(tick / beat);
    const rest = (tick - whole * beat) / beat;
    return `bar ${Math.floor(whole / beats) + 1}, beat ${(whole % beats) + 1}${rest ? ` and ${Number(rest.toFixed(2))}` : ""}`;
}
return { placeName };
})();
const curve = (() => {
/** A lane for one curve over time: points that a hand draws, moves and takes out, while something else plays along it. */
const { placeName } = place;
/** The point that is nearest to a place in pixels, not further than `reach`. */
function pointAt(places, x, y, reach) {
    let [near, far] = [null, reach];
    for (const place of places) {
        const way = Math.hypot(place.x - x, place.y - y);
        if (way <= far)
            [near, far] = [place.id, way];
    }
    return near;
}
/**
 * The place for a point that a hand wants at `at`: on the grid if it can be, between its neighbours, and at least a tick from each. Null
 * if there is no room.
 */
function roomFor(points, at, grid, length, own) {
    const others = points.filter(({ id }) => id !== own);
    const me = points.find(({ id }) => id === own);
    const from = me ? me.at : at;
    const low = Math.max(0, ...others.filter((point) => point.at < from).map((point) => point.at + 1));
    const high = Math.min(length - 1, ...others.filter((point) => point.at > from).map((point) => point.at - 1));
    if (!me && others.some((point) => point.at === Math.round(at)))
        return null;
    if (high < low)
        return null;
    const on = grid ? Math.round(at / grid) * grid : Math.round(at);
    if (on >= low && on <= high)
        return on;
    // The grid has no free line here. A point that is moved stops at its neighbour; a new one stands where the hand is.
    return Math.min(high, Math.max(low, me && grid ? on : Math.round(at)));
}
/** Room all around, in pixels, so that a point at the edge is whole. */
const EDGE = 9;
const [STILL_PX, DOUBLE_MS] = [4, 350];
const [MOUSE, FINGER] = [12, 24];
/** What an arrow and a Page key move, of the lane's whole height. */
const [ARROW, PAGE] = [0.01, 0.1];
const COLOURS = { ground: "#101216", beat: "#ffffff14", bar: "#ffffff38", line: "#78b9c4", point: "#e4e7ea", chosen: "#ffb765", head: "#ffb765" };
/** Makes `host` a lane. Its colours are style properties of the host: --curve-line, --curve-chosen and so on. */
function bindCurve(host, on, options) {
    const { label, scale, format = String, zero } = options;
    const page = host.ownerDocument;
    const window = page.defaultView;
    const canvas = page.createElement("canvas");
    const spoken = page.createElement("div");
    Object.assign(canvas.style, { position: "absolute", inset: "0", width: "100%", height: "100%" });
    Object.assign(spoken.style, { position: "absolute", width: "1px", height: "1px", overflow: "hidden", clipPath: "inset(50%)" });
    spoken.setAttribute("aria-live", "polite");
    if (window.getComputedStyle(host).position === "static")
        host.style.position = "relative";
    // A finger that goes up or down scrolls the page, unless it is on a point: see `touch`.
    host.style.touchAction = "pan-y";
    host.style.userSelect = host.style.webkitUserSelect = "none";
    host.tabIndex = 0;
    host.setAttribute("role", "application");
    host.setAttribute("aria-roledescription", "curve");
    host.setAttribute("aria-label", `${label}. Left and right go from point to point, up and down change its value, with Shift left and right move it, Enter puts one in, Delete takes it out`);
    host.append(canvas, spoken);
    let curve = { points: [], trace: [], length: 4, beat: 1, beats: 4 };
    let chosen = null;
    let grid = 0;
    let head = null;
    let [wide, high] = [0, 0];
    const pointOf = (id) => curve.points.find((point) => point.id === id);
    const xOf = (at) => EDGE + (at / curve.length) * (wide - 2 * EDGE);
    const yOf = (value) => high - EDGE - scale.place(value) * (high - 2 * EDGE);
    const atOf = (x) => ((x - EDGE) / Math.max(1, wide - 2 * EDGE)) * curve.length;
    const valueOf = (y) => scale.value(Math.min(1, Math.max(0, (high - EDGE - y) / Math.max(1, high - 2 * EDGE))));
    // ───────────── drawing ─────────────
    let due = 0;
    const paint = () => {
        due || (due = window.requestAnimationFrame(() => {
            due = 0;
            if (wide)
                draw();
        }));
    };
    function draw() {
        const pen = canvas.getContext("2d");
        // Each time, so that the page can change them while it plays.
        const style = window.getComputedStyle(host);
        const colours = Object.fromEntries(Object.entries(COLOURS).map(([name, colour]) => [name, style.getPropertyValue(`--curve-${name}`).trim() || colour]));
        const dense = window.devicePixelRatio || 1;
        const size = [Math.round(wide * dense), Math.round(high * dense)];
        if (canvas.width !== size[0] || canvas.height !== size[1])
            [canvas.width, canvas.height] = size;
        pen.setTransform(dense, 0, 0, dense, 0, 0);
        pen.fillStyle = colours.ground;
        pen.fillRect(0, 0, wide, high);
        for (let beat = 1; beat * curve.beat < curve.length; beat += 1) {
            pen.fillStyle = beat % curve.beats ? colours.beat : colours.bar;
            pen.fillRect(Math.round(xOf(beat * curve.beat)), 0, 1, high);
        }
        if (zero !== undefined) {
            pen.fillStyle = colours.beat;
            pen.fillRect(0, Math.round(yOf(zero)), wide, 1);
        }
        const { trace } = curve;
        if (trace.length > 1) {
            const line = () => {
                pen.beginPath();
                for (let i = 0; i < trace.length; i += 1) {
                    const [x, y] = [xOf((i * curve.length) / (trace.length - 1)), yOf(trace[i])];
                    if (i)
                        pen.lineTo(x, y);
                    else
                        pen.moveTo(x, y);
                }
            };
            line();
            const base = zero === undefined ? high : yOf(zero);
            pen.lineTo(xOf(curve.length), base);
            pen.lineTo(xOf(0), base);
            pen.closePath();
            pen.globalAlpha = 0.13;
            pen.fillStyle = colours.line;
            pen.fill();
            pen.globalAlpha = 1;
            line();
            pen.strokeStyle = colours.line;
            pen.lineWidth = 2;
            pen.lineJoin = "round";
            pen.stroke();
        }
        if (head) {
            pen.fillStyle = colours.head;
            pen.fillRect(xOf(head.at) - 0.75, 0, 1.5, high);
            if (head.value !== undefined)
                dot(pen, xOf(head.at), yOf(head.value), 4);
        }
        for (const point of curve.points) {
            pen.fillStyle = point.id === chosen ? colours.chosen : colours.point;
            dot(pen, xOf(point.at), yOf(point.value), point.id === chosen ? 6.5 : 5);
        }
    }
    const dot = (pen, x, y, radius) => {
        pen.beginPath();
        pen.arc(x, y, radius, 0, 2 * Math.PI);
        pen.fill();
    };
    const measure = () => {
        [wide, high] = [host.clientWidth, host.clientHeight];
        paint();
    };
    const watch = new window.ResizeObserver(measure);
    watch.observe(host);
    // ───────────── what is said ─────────────
    const sayPoint = () => {
        const point = pointOf(chosen);
        const text = point ? `${placeName(point.at, curve)}, ${format(point.value)}` : "no point chosen";
        if (spoken.textContent !== text)
            spoken.textContent = text;
    };
    const select = (id) => {
        if (id !== chosen)
            on.select(id);
    };
    let hold = null;
    let last = { id: -1, time: -Infinity }; // the last press on a point that did not move it
    const spot = (event) => {
        const { left, top } = host.getBoundingClientRect();
        return { x: event.clientX - left, y: event.clientY - top };
    };
    const near = (at, reach) => pointAt(curve.points.map((point) => ({ id: point.id, x: xOf(point.at), y: yOf(point.value) })), at.x, at.y, reach);
    const add = (x, y) => {
        const at = roomFor(curve.points, Math.min(curve.length - 1, Math.max(0, atOf(x))), grid, curve.length);
        const id = at === null ? null : on.add(at, valueOf(y));
        if (id !== null)
            select(id);
        return id;
    };
    const down = (event) => {
        if (event.button || hold || held)
            return;
        const at = spot(event);
        const mouse = event.pointerType === "mouse";
        const id = near(at, mouse ? MOUSE : FINGER);
        host.setPointerCapture(event.pointerId);
        hold = { finger: event.pointerId, ...at, id, off: { x: 0, y: 0 }, grabbed: false, moved: false };
        if (id !== null) {
            const point = pointOf(id);
            hold.off = { x: at.x - xOf(point.at), y: at.y - yOf(point.value) };
            select(id);
        }
        else if (mouse) {
            hold.id = add(at.x, at.y);
            hold.grabbed = hold.id !== null;
            if (!hold.grabbed)
                hold = null;
        }
        sayPoint();
    };
    const move = (event) => {
        if (hold?.finger !== event.pointerId)
            return;
        const at = spot(event);
        if (!hold.moved && Math.hypot(at.x - hold.x, at.y - hold.y) < STILL_PX)
            return;
        hold.moved = true;
        if (hold.id === null)
            return;
        if (!hold.grabbed && !on.grab(hold.id)) {
            hold = null;
            return;
        }
        hold.grabbed = true;
        const to = roomFor(curve.points, atOf(at.x - hold.off.x), grid, curve.length, hold.id);
        if (to !== null)
            on.move(hold.id, to, valueOf(at.y - hold.off.y));
    };
    const letGo = (cancelled) => {
        if (!hold)
            return;
        const was = hold;
        hold = null;
        if (was.grabbed) {
            if (cancelled)
                on.cancel();
            else
                on.drop();
        }
        if (!cancelled && !was.moved && was.id === null) {
            // A finger that was put down and lifted on an empty place.
            if (add(was.x, was.y) !== null)
                on.drop();
        }
        sayPoint();
    };
    const up = (event) => {
        if (hold?.finger !== event.pointerId)
            return;
        const { id, moved, grabbed } = hold;
        const cancelled = event.type !== "pointerup";
        letGo(cancelled);
        // Two presses on a point take it out. The press that put it in is none of them.
        const press = !cancelled && !moved && !grabbed && id !== null;
        if (press && last.id === id && event.timeStamp - last.time < DOUBLE_MS) {
            last = { id: -1, time: -Infinity };
            take(id);
        }
        else
            last = press ? { id, time: event.timeStamp } : { id: -1, time: -Infinity };
    };
    /** The browser asks before the first move whether the page may scroll: not with a point under the finger. */
    const touch = (event) => {
        if (event.cancelable && event.touches.length === 1 && near(spot(event.touches[0]), FINGER) !== null)
            event.preventDefault();
    };
    const hover = (event) => {
        if (!hold && event.pointerType === "mouse")
            host.style.cursor = near(spot(event), MOUSE) === null ? "crosshair" : "grab";
    };
    // ───────────── keys ─────────────
    /** The point that held arrow keys move: one change, from the first press until they are let go. `place` is its height, from 0 to 1. */
    let held = null;
    const dropKeys = () => {
        if (!held)
            return;
        held = null;
        on.drop();
        sayPoint();
    };
    /** Takes a point out. The one behind it is chosen then, or the last one. */
    const take = (id) => {
        const place = curve.points.findIndex((point) => point.id === id);
        const next = curve.points[place + 1] ?? curve.points[place - 1];
        on.remove(id);
        on.select(next?.id ?? null);
        sayPoint();
    };
    const keydown = (event) => {
        if (event.ctrlKey || event.metaKey || event.altKey)
            return;
        const right = { ArrowLeft: -1, ArrowRight: 1 }[event.key] ?? 0;
        const upward = { ArrowUp: ARROW, ArrowDown: -ARROW, PageUp: PAGE, PageDown: -PAGE }[event.key] ?? 0;
        const { points } = curve;
        const place = points.findIndex((point) => point.id === chosen);
        if (event.key === "Escape") {
            if (hold)
                letGo(true);
            else if (held) {
                held = null;
                on.cancel();
                sayPoint();
            }
            else if (chosen !== null) {
                select(null);
                sayPoint();
            }
            else
                return;
        }
        else if (event.key === "Delete" || event.key === "Backspace") {
            if (place < 0)
                return;
            dropKeys();
            take(points[place].id);
        }
        else if (event.key === "Enter") {
            event.preventDefault();
            if (event.repeat)
                return;
            dropKeys();
            // Half way from the chosen point to the next one, on the line. In an empty lane, or behind the last point: half way to the end.
            const from = points[place]?.at ?? -1;
            const at = roomFor(points, (from + (points[place + 1]?.at ?? curve.length)) / 2, grid, curve.length);
            const value = at === null ? undefined : curve.trace[Math.round((at / curve.length) * (curve.trace.length - 1))];
            const id = at === null ? null : on.add(at, value ?? scale.value(0.5));
            if (id === null)
                return;
            on.drop();
            select(id);
            sayPoint();
        }
        else if (upward || (right && event.shiftKey)) {
            const point = points[place];
            if (!point)
                return;
            if (!held) {
                if (!on.grab(point.id))
                    return;
                held = { id: point.id, at: point.at, place: scale.place(point.value) };
            }
            held.place = Math.min(1, Math.max(0, held.place + upward));
            if (right)
                held.at = roomFor(points, held.at + right * (grid || Math.round(curve.beat / 24)), grid, curve.length, point.id) ?? held.at;
            on.move(point.id, held.at, scale.value(held.place));
        }
        else if (right || event.key === "Home" || event.key === "End") {
            dropKeys();
            const to = event.key === "Home" ? 0 : event.key === "End" ? points.length - 1 : place < 0 && right < 0 ? points.length - 1 : place + right;
            if (points[to])
                select(points[to].id);
            sayPoint();
        }
        else
            return;
        event.preventDefault();
        event.stopPropagation();
    };
    const keyup = (event) => { if (/^(Arrow|Page)/.test(event.key))
        dropKeys(); };
    const blur = () => dropKeys();
    const listeners = [
        ["pointerdown", down], ["pointermove", move], ["pointermove", hover], ["pointerup", up], ["pointercancel", up], ["lostpointercapture", up],
        ["touchstart", touch], ["keydown", keydown], ["keyup", keyup], ["blur", blur],
    ];
    for (const [name, listener] of listeners)
        host.addEventListener(name, listener, { passive: false });
    return {
        show(next) { curve = next; paint(); },
        choose(id) { chosen = id; paint(); },
        setGrid(ticks) { grid = ticks; },
        playhead(at, value) { head = at === null ? null : { at, value }; paint(); },
        remove() {
            watch.disconnect();
            window.cancelAnimationFrame(due);
            for (const [name, listener] of listeners)
                host.removeEventListener(name, listener);
            for (const part of [canvas, spoken])
                part.remove();
        },
    };
}
return { pointAt, roomFor, bindCurve };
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
const fader = (() => {
/** A fader: the slider's range input standing upright, as on a mixing desk. All but its look and its drag is the slider's. */
const { bareRange, oneStyle, pullAlong } = pull;
const { bindSlider } = slider;
/** The cap's height in pixels. Its middle goes from half of that above the lower edge to half of that below the upper one. */
const FADER_CAP = 28;
const FADER = 'input[data-glyphwork="fader"][data-glyphwork]';
const STYLE = `${bareRange(FADER)}
${FADER} {
  width: var(--fader-width, 44px); height: var(--fader-height, 180px); border-radius: 6px;
  background:
    linear-gradient(var(--fader-mark, #22272e), var(--fader-mark, #22272e)) center calc((100% - ${FADER_CAP - 2}px) * (1 - var(--at)) + ${FADER_CAP / 2 - 1}px) / 70% 2px no-repeat,
    linear-gradient(var(--fader-cap, #cfd6dd), var(--fader-cap, #cfd6dd)) center calc(100% * (1 - var(--at))) / 70% ${FADER_CAP}px no-repeat,
    linear-gradient(var(--fader-track, #0c0e11), var(--fader-track, #0c0e11)) center / 4px calc(100% - ${FADER_CAP}px) no-repeat;
}
`;
/**
 * A level in decibels on a fader: fine near the top and coarse below. With `high` at 6, 0 dB is at 79 % of the way, -20 at 37 % and
 * -40 at 17 %. The lower end is `low`, for example -100 for "off".
 */
function levelScale(low, high) {
    return {
        place: (value) => (value <= low ? 0 : 10 ** ((value - high) / 60)),
        value: (place) => (place > 0 ? Math.max(low, high + 60 * Math.log10(place)) : low),
    };
}
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a fader. The call is the slider's. Its look is in the
 * style properties `--fader-width` (44px), `--fader-height` (180px), `--fader-cap`, `--fader-mark` and `--fader-track`.
 */
function bindFader(input, output, options) {
    oneStyle(input.ownerDocument, "fader", STYLE);
    input.dataset.glyphwork = "fader";
    input.setAttribute("aria-orientation", "vertical");
    const slider = bindSlider(input, output, options);
    const stop = new AbortController();
    // The cap stays under the hand.
    pullAlong(input, () => input.clientHeight - FADER_CAP, stop.signal);
    return {
        show: slider.show,
        remove() {
            stop.abort();
            delete input.dataset.glyphwork;
            input.removeAttribute("aria-orientation");
            slider.remove();
        },
    };
}
return { FADER_CAP, levelScale, bindFader };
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
const pan = (() => {
/**
 * A pan control: a range input drawn as a short bar that fills from its middle to the side. It is pulled sideways and catches in the
 * middle; keys, the double press and the text beside it are the slider's.
 */
const { bareRange, oneStyle, pullAlong } = pull;
const { bindSlider } = slider;
/** So many pixels of dragging are the way from one side to the other; ten times as many with Shift. */
const WAY = 200;
/** This part of the whole way, on each side of the middle, still is the middle. */
const CATCH = 0.03;
const PAN = 'input[data-glyphwork="pan"][data-glyphwork]';
const STYLE = `${bareRange(PAN)}
${PAN} {
  cursor: ew-resize; direction: ltr; width: var(--pan-width, 72px); height: var(--pan-height, 24px); border-radius: 4px;
  background:
    linear-gradient(var(--pan-mark, #f4f6f8), var(--pan-mark, #f4f6f8)) var(--fill) center / 3px min(100%, 24px) no-repeat,
    linear-gradient(var(--pan-middle, #8a96a3), var(--pan-middle, #8a96a3)) center / 1px min(100%, 24px) no-repeat,
    linear-gradient(90deg, transparent min(50%, var(--fill)), var(--pan-fill, #78b9c4) 0 max(50%, var(--fill)), transparent 0) center / 100% 8px no-repeat,
    linear-gradient(var(--pan-track, #55606c), var(--pan-track, #55606c)) center / 100% 8px no-repeat;
}
@media (pointer: coarse) { ${PAN} { height: var(--pan-height, 44px); } }
`;
/** A place between the sides, from -1 to 1, in words: "left 30", "centre", "right 100". */
function panText(place) {
    const much = Math.round(100 * Math.min(1, Math.abs(place)));
    return much ? `${place < 0 ? "left" : "right"} ${much}` : "centre";
}
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a pan control: `min` is left, `max` is right, and the
 * middle between them is the centre, where a double press goes unless there is a `home`. It says where the sound is to stand; how loud
 * each side gets for that is your mixer's rule. Its look is in the style properties `--pan-width` (72px), `--pan-height` (24px, for a
 * finger 44px),
 * `--pan-fill`, `--pan-track`, `--pan-middle` and `--pan-mark`.
 */
function bindPan(input, output, options) {
    const [low, high] = [Number(input.min || 0), Number(input.max || 100)];
    const [middle, half] = [(low + high) / 2, (high - low) / 2];
    oneStyle(input.ownerDocument, "pan", STYLE);
    input.dataset.glyphwork = "pan";
    const slider = bindSlider(input, output, {
        unit: "",
        home: middle,
        format: (value) => panText((value - middle) / half),
        ...options,
    });
    const stop = new AbortController();
    pullAlong(input, () => WAY, stop.signal, {
        sideways: true,
        settle: (at) => (Math.abs(at - middle) <= 2 * half * CATCH ? middle : at),
    });
    return {
        show: slider.show,
        remove() {
            stop.abort();
            delete input.dataset.glyphwork;
            slider.remove();
        },
    };
}
return { panText, bindPan };
})();
const piano_roll = (() => {
/**
 * A piano roll: notes on a grid of time and keys, with a keyboard at the side and their velocities below.
 *
 * It changes no note itself. It draws the notes it is given and says what the person does: draw, choose, move, lengthen, make
 * louder, remove, listen. The application makes the edit and gives the notes back with `show`.
 *
 * By hand: press an empty place for a note, or drag there for a longer one. Drag a note to move it, its right end to make it
 * longer. Two fingers move and zoom the view and never draw.
 * With the keyboard: arrows move a cursor, Enter draws a note there or chooses the one that is there. The same arrows then
 * move the chosen notes; with Shift they change length and velocity. Escape lets them go.
 */
const { placeName } = place;
const NAMES = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
/** The name of a MIDI key, with its octave: 60 is C4. */
function keyName(key) {
    return `${NAMES[((key % 12) + 12) % 12]}${Math.floor(key / 12) - 1}`;
}
const isBlack = (key) => [1, 3, 6, 8, 10].includes(((key % 12) + 12) % 12);
/** How far something at `at` has to move so that, `by` further, it is on the grid. Without a grid just `by`. */
function snapMove(at, by, grid) {
    return grid > 0 ? Math.round((at + by) / grid) * grid - at : Math.round(by);
}
const beatsLong = (ticks, beat) => {
    const long = Number((ticks / beat).toFixed(2));
    return `${long} beat${long === 1 ? "" : "s"}`;
};
/** The view kept inside the clip and the 128 keys, in a grid of this many pixels. */
function keepView(view, length, width, height) {
    const ticks = Math.min(Math.max(view.ticks, length / Math.max(width, 1) / 64), length / Math.max(width, 1));
    const row = Math.max(Math.min(view.row, 40), Math.min(6, height / 24), height / 128);
    return {
        ticks, row,
        left: Math.max(0, Math.min(view.left, length - width * ticks)),
        top: Math.min(128, Math.max(view.top, height / row)),
    };
}
/** Which note is at this place, and whether it is held by its right end. The one drawn last wins, and `ends` pixels are an end. */
function noteAt(notes, view, x, y, ends) {
    const key = Math.ceil(view.top - y / view.row) - 1;
    let near = null;
    for (let i = notes.length - 1; i >= 0; i -= 1) {
        const note = notes[i];
        if (note.key !== key)
            continue;
        const from = (note.start - view.left) / view.ticks;
        const to = (note.start + note.length - view.left) / view.ticks;
        // A short note keeps its middle. One too narrow for two grips is moved wherever it is taken: its end is only the room behind it.
        const end = to - from < ends * 1.5 ? to : Math.max(from + (to - from) * 0.6, to - ends);
        if (x >= from && x < to)
            return { note, end: x >= end };
        if (x >= to && x < to + ends * 0.6)
            near ?? (near = { note, end: true });
    }
    return near;
}
const [KEYS_WIDE, RULER, BENDS] = [46, 24, 64];
/** A finger that has not moved this far or stayed this long may still become one of two. */
const [STILL_PX, FINGER_MS] = [6, 110];
const COLOURS = {
    ground: "#14171b", black: "#101215", line: "#ffffff0d", beat: "#ffffff1c", bar: "#ffffff45", text: "#929ba6",
    note: "#78b9c4", chosen: "#ffb765", sounding: "#ffffff", head: "#ffb765", white: "#d5dade", ink: "#22272e", cursor: "#e4e7ea",
};
/** Makes `host` a piano roll. Its colours are style properties of the host: --roll-note, --roll-chosen and so on. */
function bindPianoRoll(host, on, label = "Piano roll") {
    const page = host.ownerDocument;
    const window = page.defaultView;
    const back = page.createElement("canvas");
    const front = page.createElement("canvas");
    const spoken = page.createElement("div");
    for (const canvas of [back, front])
        Object.assign(canvas.style, { position: "absolute", inset: "0", width: "100%", height: "100%" });
    Object.assign(spoken.style, { position: "absolute", width: "1px", height: "1px", overflow: "hidden", clipPath: "inset(50%)" });
    spoken.setAttribute("aria-live", "polite");
    if (window.getComputedStyle(host).position === "static")
        host.style.position = "relative";
    host.style.touchAction = "none";
    host.style.userSelect = host.style.webkitUserSelect = "none";
    host.tabIndex = 0;
    host.setAttribute("role", "application");
    host.setAttribute("aria-roledescription", "piano roll");
    host.setAttribute("aria-label", `${label}. Arrow keys move, Enter draws or chooses a note, Escape lets it go`);
    host.append(back, front, spoken);
    let clip = { notes: [], length: 4, beat: 1, beats: 4 };
    let chosen = new Set();
    let grid = 0;
    let tool = "draw";
    let view = { left: 0, ticks: 1, top: 84, row: 14 };
    let fitted = false;
    let head = null;
    let begins = 0;
    let cursor = { tick: 0, key: 60 };
    let [wide, high, bends] = [0, 0, 0]; // the grid's size, and that of the velocities below it
    let colours = COLOURS;
    /** Drawn, and not yet a note. */
    let ghost = null;
    let box = null;
    let pressed = null; // the key that is held at the side, or heard
    // ───────────── drawing ─────────────
    const xOf = (tick) => KEYS_WIDE + (tick - view.left) / view.ticks;
    const yOf = (key) => RULER + (view.top - key - 1) * view.row;
    const tickAt = (x) => view.left + (x - KEYS_WIDE) * view.ticks;
    const keyAt = (y) => Math.min(127, Math.max(0, Math.ceil(view.top - (y - RULER) / view.row) - 1));
    let due = 0;
    let whole = true;
    const paint = (all = true) => {
        whole || (whole = all);
        due || (due = window.requestAnimationFrame(() => {
            due = 0;
            if (!wide)
                return;
            if (whole)
                paintBack();
            whole = false;
            paintFront();
        }));
    };
    const fresh = (canvas) => {
        const ctx = canvas.getContext("2d");
        const scale = window.devicePixelRatio || 1;
        const [w, h] = [Math.round(host.clientWidth * scale), Math.round(host.clientHeight * scale)];
        if (canvas.width !== w || canvas.height !== h)
            [canvas.width, canvas.height] = [w, h];
        ctx.setTransform(scale, 0, 0, scale, 0, 0);
        ctx.clearRect(0, 0, host.clientWidth, host.clientHeight);
        ctx.font = `11px ${window.getComputedStyle(host).fontFamily || "sans-serif"}`;
        ctx.textBaseline = "middle";
        return ctx;
    };
    const inGrid = (ctx, draw, below = false) => {
        ctx.save();
        ctx.beginPath();
        ctx.rect(KEYS_WIDE, below ? RULER + high : RULER, wide, below ? bends : high);
        ctx.clip();
        draw();
        ctx.restore();
    };
    const drawNote = (ctx, note, colour, edge) => {
        const [x, y, w] = [xOf(note.start), yOf(note.key), Math.max(3, note.length / view.ticks - 1)];
        ctx.globalAlpha = 0.35 + (0.65 * note.velocity) / 127;
        ctx.fillStyle = colour;
        ctx.beginPath();
        ctx.roundRect(x, y + 1, w, view.row - 2, Math.min(3, w / 2));
        ctx.fill();
        ctx.globalAlpha = 1;
        if (edge) {
            ctx.strokeStyle = edge;
            ctx.lineWidth = 1.5;
            ctx.stroke();
        }
        if (view.row >= 13 && w > 30) {
            ctx.fillStyle = colours.ink;
            ctx.fillText(keyName(note.key), x + 5, y + view.row / 2 + 0.5);
        }
    };
    function paintBack() {
        const ctx = fresh(back);
        const { notes, length, beat, beats } = clip;
        const end = Math.min(KEYS_WIDE + wide, xOf(length));
        ctx.fillStyle = colours.ground;
        ctx.fillRect(KEYS_WIDE, RULER, end - KEYS_WIDE, high + bends);
        inGrid(ctx, () => {
            for (let key = keyAt(RULER + high - 1); key <= keyAt(RULER); key += 1) {
                ctx.fillStyle = isBlack(key) ? colours.black : colours.line;
                if (isBlack(key))
                    ctx.fillRect(KEYS_WIDE, yOf(key), wide, view.row);
                else if (key % 12 === 0 || key % 12 === 5)
                    ctx.fillRect(KEYS_WIDE, yOf(key) + view.row - 1, wide, 1);
            }
        });
        // Lines closer together than nine pixels would be a grey area.
        const step = [grid, beat, beat * beats].find((ticks) => ticks > 0 && ticks / view.ticks >= 9) ?? beat * beats * Math.ceil((9 * view.ticks) / (beat * beats));
        for (let tick = Math.ceil(view.left / step) * step; tick <= length && xOf(tick) <= KEYS_WIDE + wide; tick += step) {
            const bar = tick % (beat * beats) === 0;
            ctx.fillStyle = bar ? colours.bar : tick % beat === 0 ? colours.beat : colours.line;
            ctx.fillRect(Math.round(xOf(tick)), bar ? 4 : RULER, 1, RULER + high + bends - (bar ? 4 : RULER));
        }
        ctx.fillStyle = colours.text;
        let free = -Infinity;
        for (let bar = Math.floor(view.left / beat / beats); bar * beat * beats < length; bar += 1) {
            const x = xOf(bar * beat * beats) + 5;
            if (x < free || x < KEYS_WIDE || x > KEYS_WIDE + wide)
                continue;
            ctx.fillText(String(bar + 1), x, RULER / 2);
            free = x + 24;
        }
        inGrid(ctx, () => { for (const note of notes)
            drawNote(ctx, note, chosen.has(note.id) ? colours.chosen : colours.note); });
        if (bends) {
            ctx.fillStyle = colours.bar;
            ctx.fillRect(0, RULER + high, KEYS_WIDE + wide, 1);
            ctx.fillStyle = colours.text;
            ctx.fillText("Velocity", 2, RULER + high + bends / 2, KEYS_WIDE - 5);
            inGrid(ctx, () => {
                // The chosen ones in front.
                for (const front of [false, true]) {
                    for (const note of notes) {
                        if (chosen.has(note.id) !== front)
                            continue;
                        const tall = ((bends - 8) * note.velocity) / 127;
                        const [x, y] = [xOf(note.start), RULER + high + bends - tall];
                        ctx.fillStyle = front ? colours.chosen : colours.note;
                        ctx.fillRect(x, y, 2, tall);
                        ctx.fillRect(x, y, 8, 3);
                    }
                }
            }, true);
        }
    }
    function paintFront() {
        const ctx = fresh(front);
        const sounding = new Set(pressed === null ? [] : [pressed]);
        inGrid(ctx, () => {
            if (head !== null) {
                for (const note of clip.notes) {
                    if (note.start > head || note.start + note.length <= head)
                        continue;
                    sounding.add(note.key);
                    drawNote(ctx, { ...note, velocity: 127 }, colours.sounding);
                }
            }
            if (ghost)
                drawNote(ctx, { ...ghost, velocity: 100 }, colours.chosen, colours.cursor);
            if (box) {
                const at = [Math.min(box.x, box.toX), Math.min(box.y, box.toY), Math.abs(box.toX - box.x), Math.abs(box.toY - box.y)];
                ctx.fillStyle = colours.beat;
                ctx.fillRect(...at);
                ctx.strokeStyle = colours.cursor;
                ctx.strokeRect(...at);
            }
            if (keyed && !chosen.size) {
                ctx.strokeStyle = colours.cursor;
                ctx.lineWidth = 2;
                ctx.strokeRect(xOf(cursor.tick) + 1, yOf(cursor.key) + 1, Math.max(6, (grid || clip.beat / 4) / view.ticks - 2), view.row - 2);
            }
        });
        if (head !== null && xOf(head) >= KEYS_WIDE && xOf(head) <= KEYS_WIDE + wide) {
            ctx.fillStyle = colours.head;
            ctx.fillRect(xOf(head) - 1, 0, 2, RULER + high + bends);
        }
        if (xOf(begins) >= KEYS_WIDE && xOf(begins) <= KEYS_WIDE + wide) {
            ctx.fillStyle = colours.head;
            ctx.beginPath();
            ctx.moveTo(xOf(begins) - 5, RULER - 8);
            ctx.lineTo(xOf(begins) + 5, RULER - 8);
            ctx.lineTo(xOf(begins), RULER);
            ctx.fill();
        }
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, RULER, KEYS_WIDE, high);
        ctx.clip();
        for (let key = keyAt(RULER + high - 1); key <= keyAt(RULER); key += 1) {
            ctx.fillStyle = sounding.has(key) ? colours.head : isBlack(key) ? colours.ink : colours.white;
            ctx.fillRect(0, yOf(key) + 0.5, KEYS_WIDE - 3, view.row - 1);
            if (key % 12 !== 0 && !(sounding.has(key) && view.row >= 11))
                continue;
            ctx.fillStyle = colours.ink;
            if (view.row >= 8)
                ctx.fillText(keyName(key), KEYS_WIDE - 28, yOf(key) + view.row / 2 + 0.5);
        }
        ctx.restore();
    }
    // ───────────── the view ─────────────
    const look = (next) => {
        view = keepView({ ...view, ...next }, clip.length, wide, high);
        paint();
    };
    /** Closer by these factors, and what is at this place stays there. */
    const zoomAt = (byTime, byKeys, x = KEYS_WIDE + wide / 2, y = RULER + high / 2) => {
        const [tick, key] = [tickAt(x), view.top - (y - RULER) / view.row];
        const next = keepView({ ...view, ticks: view.ticks / byTime, row: view.row * byKeys }, clip.length, wide, high);
        look({ ...next, left: tick - (x - KEYS_WIDE) * next.ticks, top: key + (y - RULER) / next.row });
    };
    const reveal = (from, to, key) => {
        const seen = wide * view.ticks;
        let { left, top } = view;
        if (to > left + seen)
            left = to - seen;
        if (from < left)
            left = from;
        if (key + 1 > top)
            top = key + 1;
        if (key < top - high / view.row)
            top = key + high / view.row;
        if (left !== view.left || top !== view.top)
            look({ left, top });
    };
    const fit = () => {
        if (!wide)
            return;
        fitted = true;
        const keys = clip.notes.map((note) => note.key);
        const [low, up] = keys.length ? [Math.min(...keys), Math.max(...keys)] : [57, 74];
        const finger = window.matchMedia("(pointer: coarse)").matches;
        // Rows that a hand can hit, even if not all keys fit then for a finger; and on a narrow screen two bars and not all of them.
        const row = Math.min(24, Math.max(finger ? 22 : 10, high / (up - low + 5)));
        const ticks = Math.min(clip.length / wide, (clip.beat * (wide < 500 ? clip.beats * 2 : 1e6)) / wide);
        look({ left: 0, ticks, row, top: (low + up + 1) / 2 + high / row / 2 });
    };
    const measure = () => {
        const [w, h] = [host.clientWidth, host.clientHeight];
        bends = h > 300 ? BENDS : 0;
        wide = Math.max(0, w - KEYS_WIDE);
        high = Math.max(0, h - RULER - bends);
        const style = window.getComputedStyle(host);
        colours = Object.fromEntries(Object.entries(COLOURS).map(([name, colour]) => [name, style.getPropertyValue(`--roll-${name}`).trim() || colour]));
        if (!fitted)
            fit();
        else
            look({});
    };
    const watch = new window.ResizeObserver(measure);
    watch.observe(host);
    // ───────────── what is said ─────────────
    const noteById = (id) => clip.notes.find((note) => note.id === id);
    const say = (text) => { if (spoken.textContent !== text)
        spoken.textContent = text; };
    const sayNotes = () => {
        const [first] = [...chosen].map(noteById);
        if (!first)
            return;
        if (chosen.size > 1)
            say(`${chosen.size} notes chosen, the first ${keyName(first.key)}, ${placeName(first.start, clip)}`);
        else
            say(`${keyName(first.key)}, ${placeName(first.start, clip)}, ${beatsLong(first.length, clip.beat)} long, velocity ${first.velocity}`);
    };
    const hear = (key) => {
        if (pressed === key)
            return;
        pressed = key;
        on.tap(key);
        paint(false);
    };
    const fingers = new Map();
    let hold = null;
    let pinch = null;
    let timer = 0;
    let keyed = false; // the keyboard was used last
    const spot = (event) => {
        const { left, top } = host.getBoundingClientRect();
        return { x: event.clientX - left, y: event.clientY - top };
    };
    const ends = (event) => (event.pointerType === "mouse" ? 8 : 16);
    const gridFloor = (tick) => (grid ? Math.floor(tick / grid) * grid : Math.round(tick));
    /** The one finger is a hand at work, not one of two. */
    const begin = () => {
        window.clearTimeout(timer);
        if (hold?.kind !== "wait")
            return;
        if (tool === "select" || hold.add) {
            hold.kind = "box";
            return;
        }
        hold.kind = "draw";
        const start = Math.max(0, Math.min(gridFloor(hold.tick), clip.length - 1));
        ghost = { start, key: hold.key, length: Math.min(grid || Math.round(clip.beat / 4), clip.length - start) };
        hear(hold.key);
        paint(false);
    };
    const down = (event) => {
        if (event.button)
            return;
        const at = spot(event);
        keyed = false;
        host.setPointerCapture(event.pointerId);
        fingers.set(event.pointerId, at);
        if (fingers.size === 2) {
            letGo(true);
            pinch = { from: [...fingers.values()], view };
            return;
        }
        if (fingers.size > 2 || held)
            return;
        const add = event.shiftKey || event.ctrlKey || event.metaKey;
        const [tick, key] = [tickAt(at.x), keyAt(at.y)];
        const base = { ...at, tick, key, moved: false, grabbed: false, add };
        if (at.y < RULER) {
            if (at.x >= KEYS_WIDE) {
                hold = { ...base, kind: "ruler" };
                on.seek(Math.max(0, Math.min(tick, clip.length - 1)));
            }
        }
        else if (at.y >= RULER + high) {
            // The stem that is nearest, the chosen ones before the others.
            const near = clip.notes.map((note) => ({ note, far: Math.abs(xOf(note.start) + 2 - at.x) })).filter(({ far }) => far < ends(event) + 4)
                .sort((a, b) => Number(chosen.has(b.note.id)) - Number(chosen.has(a.note.id)) || a.far - b.far)[0];
            if (!near)
                return;
            if (!chosen.has(near.note.id))
                on.select([near.note.id]);
            hold = { ...base, kind: "bend", note: near.note };
        }
        else if (at.x < KEYS_WIDE) {
            hold = { ...base, kind: "keys" };
            hear(key);
        }
        else {
            const hit = noteAt(clip.notes, view, at.x - KEYS_WIDE, at.y - RULER, ends(event));
            if (!hit) {
                hold = { ...base, kind: "wait" };
                if (event.pointerType === "mouse")
                    begin();
                else
                    timer = window.setTimeout(begin, FINGER_MS);
                return;
            }
            const { note, end } = hit;
            cursor = { tick: note.start, key: note.key };
            const has = chosen.has(note.id);
            const more = add || tool === "select";
            if (!has)
                on.select(more ? [...chosen, note.id] : [note.id]);
            sayNotes();
            // Pressed and not moved, a chosen note is let go, or the only one that stays chosen.
            hold = { ...base, kind: end ? "end" : "move", note, still: !has ? undefined : more ? [...chosen].filter((id) => id !== note.id) : [note.id] };
            hear(note.key);
        }
    };
    const follow = () => {
        const [at] = fingers.values();
        if (!hold || !at)
            return;
        const { kind, note } = hold;
        if (!hold.moved && Math.hypot(at.x - hold.x, at.y - hold.y) < STILL_PX)
            return;
        hold.moved = true;
        if (kind === "wait")
            begin();
        const by = tickAt(at.x) - hold.tick;
        if (hold.kind === "ruler")
            on.seek(Math.max(0, Math.min(tickAt(at.x), clip.length - 1)));
        else if (hold.kind === "keys")
            hear(keyAt(at.y));
        else if (hold.kind === "draw" && ghost) {
            const to = grid ? Math.ceil(tickAt(at.x) / grid) * grid : Math.round(tickAt(at.x));
            ghost.length = Math.max(grid || 1, Math.min(to, clip.length) - ghost.start);
            paint(false);
        }
        else if (hold.kind === "box") {
            box = { x: xOf(hold.tick), y: yOf(hold.key) + view.row / 2, toX: at.x, toY: at.y };
            paint(false);
        }
        else if (note) {
            hold.grabbed || (hold.grabbed = on.grab());
            if (!hold.grabbed)
                return;
            if (hold.kind === "bend")
                on.bend(Math.round(((hold.y - at.y) * 127) / (bends - 8)));
            else if (hold.kind === "end")
                on.stretch(Math.max(snapMove(note.start + note.length, by, grid), Math.min(0, (grid || 1) - note.length)));
            else {
                const byKeys = Math.min(127 - note.key, Math.max(-note.key, keyAt(at.y) - hold.key));
                on.drag(snapMove(note.start, by, grid), byKeys);
                hear(note.key + byKeys);
            }
        }
    };
    /** Near the edge the view moves on under the hand. */
    let pulling = 0;
    const pull = () => {
        pulling = 0;
        const [at] = fingers.values();
        if (!hold?.moved || !at || !["draw", "box", "move", "end"].includes(hold.kind))
            return;
        const past = (place, from, to) => (place < from + 12 ? Math.max(-12, place - from - 12) : place > to - 12 ? Math.min(12, place - to + 12) : 0);
        const [x, y] = [past(at.x, KEYS_WIDE, KEYS_WIDE + wide), past(at.y, RULER, RULER + high)];
        const was = view;
        if (x || y)
            look({ left: view.left + x * view.ticks * 0.6, top: view.top - (y * 0.3) / view.row });
        if (was.left === view.left && was.top === view.top)
            return;
        follow();
        pulling = window.requestAnimationFrame(pull);
    };
    const move = (event) => {
        const at = spot(event);
        if (!fingers.has(event.pointerId)) {
            const hit = at.x >= KEYS_WIDE && at.y >= RULER && at.y < RULER + high ? noteAt(clip.notes, view, at.x - KEYS_WIDE, at.y - RULER, 8) : null;
            host.style.cursor = hit ? (hit.end ? "ew-resize" : "grab") : at.y >= RULER + high ? "ns-resize" : tool === "draw" && at.x >= KEYS_WIDE && at.y >= RULER ? "crosshair" : "";
            return;
        }
        fingers.set(event.pointerId, at);
        if (pinch) {
            if (fingers.size < 2)
                return;
            const [a, b] = pinch.from;
            const [c, d] = [...fingers.values()];
            // Fingers that lie beside each other zoom the time, those above each other the keys.
            const [far, tall] = [Math.abs(b.x - a.x), Math.abs(b.y - a.y)];
            const byTime = far > 50 ? Math.max(Math.abs(d.x - c.x), 20) / far : 1;
            const byKeys = tall > 50 ? Math.max(Math.abs(d.y - c.y), 20) / tall : 1;
            const from = pinch.view;
            const next = keepView({ ...from, ticks: from.ticks / byTime, row: from.row * byKeys }, clip.length, wide, high);
            look({
                ...next,
                left: from.left + ((a.x + b.x) / 2 - KEYS_WIDE) * from.ticks - ((c.x + d.x) / 2 - KEYS_WIDE) * next.ticks,
                top: from.top - ((a.y + b.y) / 2 - RULER) / from.row + ((c.y + d.y) / 2 - RULER) / next.row,
            });
            return;
        }
        follow();
        pulling || (pulling = window.requestAnimationFrame(pull));
    };
    /** The hand is gone, or `cancelled`: what it did is taken back. */
    const letGo = (cancelled) => {
        window.clearTimeout(timer);
        if (hold?.kind === "wait" && !cancelled)
            begin();
        const was = hold;
        hold = null;
        hear(null);
        if (was?.grabbed) {
            if (cancelled)
                on.cancel();
            else
                on.drop();
            sayNotes();
        }
        if (was?.still && !was.moved && !cancelled)
            on.select(was.still);
        const [drawn, around] = [ghost, box];
        ghost = box = null;
        if (!cancelled && drawn) {
            cursor = { tick: drawn.start, key: drawn.key };
            on.add(drawn);
            sayNotes();
        }
        else if (!cancelled && was?.kind === "box") {
            const within = !around ? [] : clip.notes.filter((note) => xOf(note.start) < Math.max(around.x, around.toX) && xOf(note.start + note.length) > Math.min(around.x, around.toX)
                && yOf(note.key) < Math.max(around.y, around.toY) && yOf(note.key) + view.row > Math.min(around.y, around.toY)).map((note) => note.id);
            on.select(was.add ? [...new Set([...chosen, ...within])] : within);
            sayNotes();
        }
        paint(false);
    };
    const up = (event) => {
        if (!fingers.has(event.pointerId))
            return;
        if (!pinch && fingers.size === 1)
            letGo(event.type !== "pointerup");
        fingers.delete(event.pointerId);
        // The last finger of two draws nothing.
        if (!fingers.size)
            pinch = null;
    };
    const wheel = (event) => {
        event.preventDefault();
        const unit = event.deltaMode ? 20 : 1;
        const at = spot(event);
        if (event.ctrlKey || event.metaKey)
            zoomAt(Math.exp(-event.deltaY * unit * 0.01), 1, at.x, at.y);
        else if (event.altKey)
            zoomAt(1, Math.exp(-event.deltaY * unit * 0.004), at.x, at.y);
        else {
            const [x, y] = event.shiftKey && !event.deltaX ? [event.deltaY, 0] : [event.deltaX, event.deltaY];
            look({ left: view.left + x * unit * view.ticks, top: view.top - (y * unit) / view.row });
        }
    };
    // ───────────── keys ─────────────
    /** The notes a held arrow key moves: one change, from the first press until it is let go. */
    let held = null;
    const dropKeys = () => {
        if (!held)
            return;
        held = null;
        on.drop();
        hear(null);
        sayNotes();
    };
    const sayCursor = () => {
        const here = clip.notes.filter((note) => note.key === cursor.key && note.start <= cursor.tick && note.start + note.length > cursor.tick);
        say(`${keyName(cursor.key)}, ${placeName(cursor.tick, clip)}, ${here.length ? "a note" : "empty"}`);
    };
    const keydown = (event) => {
        if (event.ctrlKey || event.metaKey || event.altKey)
            return;
        const step = grid || Math.round(clip.beat / 4);
        const [right, upward] = [{ ArrowLeft: -1, ArrowRight: 1 }[event.key] ?? 0, { ArrowUp: 1, ArrowDown: -1, PageUp: 12, PageDown: -12 }[event.key] ?? 0];
        const notes = [...chosen].map(noteById).filter((note) => note !== undefined);
        if (event.key === "Escape") {
            if (hold)
                letGo(true);
            else if (held) {
                held = null;
                on.cancel();
                hear(null);
            }
            else if (chosen.size) {
                on.select([]);
                keyed = true;
                sayCursor();
            }
            else
                return;
        }
        else if (event.key === "Delete" || event.key === "Backspace") {
            if (!chosen.size)
                return;
            dropKeys();
            on.remove();
            keyed = true;
            sayCursor();
        }
        else if (event.key === "Enter") {
            if (event.repeat)
                return void event.preventDefault();
            const here = clip.notes.find((note) => note.key === cursor.key && note.start <= cursor.tick && note.start + note.length > cursor.tick);
            if (here)
                on.select(event.shiftKey ? [...chosen, here.id] : [here.id]);
            else
                on.add({ start: cursor.tick, length: Math.min(step, clip.length - cursor.tick), key: cursor.key });
            hear(cursor.key);
            sayNotes();
        }
        else if ((right || upward) && notes.length) {
            if (!held) {
                if (!on.grab())
                    return;
                held = { ticks: 0, keys: 0, longer: 0, louder: 0, note: notes[0] };
            }
            const { note } = held;
            if (event.shiftKey && right)
                on.stretch(held.longer = Math.max(held.longer + right * step, Math.min(0, 1 - note.length)));
            else if (event.shiftKey)
                on.bend(held.louder += Math.sign(upward) * 4);
            else {
                held.ticks = Math.max(-note.start, held.ticks + right * step);
                held.keys = Math.min(127 - note.key, Math.max(-note.key, held.keys + upward));
                on.drag(held.ticks, held.keys);
                cursor = { tick: note.start + held.ticks, key: note.key + held.keys };
                if (upward)
                    hear(cursor.key);
            }
            const now = noteById(note.id);
            if (now)
                reveal(now.start, now.start + Math.min(now.length, wide * view.ticks), now.key);
        }
        else if (right || upward || event.key === "Home" || event.key === "End") {
            const last = Math.max(0, gridFloor(clip.length - 1));
            cursor = {
                tick: event.key === "Home" ? 0 : event.key === "End" ? last : Math.min(last, Math.max(0, (right > 0 ? gridFloor(cursor.tick) : Math.ceil(cursor.tick / step) * step) + right * step)),
                key: Math.min(127, Math.max(0, cursor.key + upward)),
            };
            keyed = true;
            reveal(cursor.tick, cursor.tick + step, cursor.key);
            sayCursor();
        }
        else
            return;
        event.preventDefault();
        event.stopPropagation();
        paint();
    };
    const keyup = (event) => {
        if (/^(Arrow|Page)/.test(event.key))
            dropKeys();
        if (event.key === "Enter")
            hear(null);
    };
    const focus = () => { keyed = host.matches(":focus-visible"); if (keyed && !chosen.size) {
        reveal(cursor.tick, cursor.tick, cursor.key);
        sayCursor();
    } paint(false); };
    const blur = () => { dropKeys(); keyed = false; hear(null); paint(false); };
    const listeners = [
        ["pointerdown", down], ["pointermove", move], ["pointerup", up], ["pointercancel", up], ["lostpointercapture", up],
        ["wheel", wheel], ["keydown", keydown], ["keyup", keyup], ["focus", focus], ["blur", blur],
    ];
    for (const [name, listener] of listeners)
        host.addEventListener(name, listener, { passive: false });
    return {
        show(next) {
            const other = next.length !== clip.length;
            clip = next;
            if (other) {
                cursor.tick = Math.min(cursor.tick, clip.length - 1);
                if (fitted)
                    look({});
            }
            paint();
        },
        choose(ids) { chosen = new Set(ids); paint(); },
        setGrid(ticks) { grid = ticks; cursor.tick = gridFloor(cursor.tick); paint(); },
        setTool(next) { tool = next; },
        playhead(tick) {
            const seen = (at) => at >= view.left && at < view.left + wide * view.ticks;
            // The page turns when it was followed until now, and not under a hand.
            const turn = tick !== null && !seen(tick) && (head === null || seen(head) || tick < head) && !fingers.size && !held;
            head = tick;
            if (turn)
                look({ left: tick });
            else
                paint(false);
        },
        mark(tick) { begins = tick; paint(false); },
        zoom(factor) { zoomAt(factor, 1); },
        fit,
        remove() {
            watch.disconnect();
            window.cancelAnimationFrame(due);
            window.cancelAnimationFrame(pulling);
            window.clearTimeout(timer);
            for (const [name, listener] of listeners)
                host.removeEventListener(name, listener);
            for (const part of [back, front, spoken])
                part.remove();
        },
    };
}
return { keyName, snapMove, keepView, noteAt, bindPianoRoll };
})();
const steps = (() => {
/** Rows of steps for a pattern: tapped, or drawn over with one stroke. */
const STYLE = `
:where([data-glyphwork="steps"]) { display: grid; gap: 10px; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
:where([data-glyphwork="steps"] [role="row"]) { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
:where([data-glyphwork="steps"] [role="rowheader"]) { flex: 1; }
:where([data-glyphwork="steps"] .cells) { flex: 1 0 100%; display: grid; touch-action: pan-y; cursor: pointer; }
:where([data-glyphwork="steps"] .cells b) { height: var(--steps-height, 36px); margin: 1px; border-radius: 4px; background: linear-gradient(to top, var(--steps-on, #ffb765) var(--level), var(--steps-off, #8884) 0); }
:where([data-glyphwork="steps"] .cells b.beat) { box-shadow: inset 0 2px var(--steps-beat, #929ba6); }
:where([data-glyphwork="steps"] .cells b.lit) { outline: 2px solid var(--steps-light, #78b9c4); }
:where([data-glyphwork="steps"] .cells b:focus-visible) { outline: 3px solid; }
`;
/** How far a finger goes sideways before it draws. Until then it may be on its way to scroll the page. */
const SIDEWAYS = 6;
/**
 * Fills `element` with a row of steps for each name. No step is narrower than `--steps-min`, 24px: if they do not fit, each row breaks
 * into lines of one length that begin on a beat. The steps are `b` elements with the classes `beat` and `lit` and their level in `data-level`; any
 * rule of the page's own style comes before the ones here.
 */
function bindSteps(element, options) {
    const { levels = ["off", "on"], spaceAndDigits = true, onChange, onStroke } = options;
    let { steps, beats = [] } = options;
    const page = element.ownerDocument;
    const window = page.defaultView;
    const make = (tag, into) => {
        const made = page.createElement(tag);
        into.append(made);
        return made;
    };
    element.dataset.glyphwork = "steps";
    element.setAttribute("role", "grid");
    if (!element.hasAttribute("aria-label"))
        element.setAttribute("aria-label", "Steps");
    const style = make("style", element);
    style.textContent = STYLE;
    const lines = options.rows.map((row) => {
        const { name, head = [] } = typeof row === "string" ? { name: row } : row;
        const line = make("div", element);
        line.setAttribute("role", "row");
        const title = make("span", line);
        title.setAttribute("role", "rowheader");
        title.textContent = name;
        for (const button of head) {
            const place = make("span", line);
            place.setAttribute("role", "gridcell");
            place.append(button);
            button.tabIndex = -1;
        }
        const box = make("div", line);
        box.className = "cells";
        box.setAttribute("role", "presentation");
        return { name, head, line, box, cells: [], levels: [] };
    });
    // ───────────── what is drawn ─────────────
    /** The one step that Tab goes to, how many steps lie side by side, and the step that plays. Step -1 is the last button before the steps. */
    let at = { row: 0, step: 0 };
    let across = steps;
    let lit = null;
    const draw = (row, step) => {
        const { name, cells, levels: has } = lines[row];
        const cell = cells[step];
        if (!cell)
            return;
        const level = has[step] ?? 0;
        cell.dataset.level = `${level}`;
        cell.style.setProperty("--level", `${(100 * level) / (levels.length - 1)}%`);
        cell.setAttribute("aria-label", `${name}, step ${step + 1}, ${levels[level]}`);
    };
    const light = (step) => {
        for (const { cells } of lines) {
            if (lit !== null)
                cells[lit]?.classList.remove("lit");
            if (step !== null)
                cells[step]?.classList.add("lit");
        }
        lit = step;
    };
    const placeOf = (row, step) => {
        const line = lines[row];
        return step < 0 ? line?.head[line.head.length + step] : line?.cells[step];
    };
    const focus = (row, step, take = true, preventScroll = false) => {
        const last = placeOf(at.row, at.step);
        if (last)
            last.tabIndex = -1;
        at = { row, step };
        const cell = placeOf(row, step);
        cell.tabIndex = 0;
        if (take)
            cell.focus({ preventScroll });
    };
    const measure = () => {
        const { box } = lines[0];
        const least = parseFloat(window.getComputedStyle(element).getPropertyValue("--steps-min")) || 24;
        const counts = Array.from({ length: steps }, (_, less) => steps - less).filter((count) => box.clientWidth / count >= least);
        const onBeats = (count) => {
            for (let step = count; step < steps; step += count)
                if (beats.length && !beats.includes(step))
                    return false;
            return count > 1;
        };
        // Not on the screen yet: it comes here again when it is.
        if (!box.clientWidth)
            across = steps;
        else
            across = counts.find((count) => steps % count === 0 && onBeats(count)) ?? counts.find(onBeats) ?? counts[0] ?? 1;
        for (const line of lines)
            line.box.style.gridTemplateColumns = `repeat(${across}, minmax(0, 1fr))`;
    };
    const build = () => {
        const held = placeOf(at.row, at.step) === page.activeElement && page.activeElement !== null;
        lines.forEach(({ box, cells }, row) => {
            for (const cell of cells.splice(steps))
                cell.remove();
            while (cells.length < steps) {
                const cell = make("b", box);
                cell.setAttribute("role", "gridcell");
                cell.tabIndex = -1;
                cells.push(cell);
                draw(row, cells.length - 1);
            }
            cells.forEach((cell, step) => cell.classList.toggle("beat", beats.includes(step)));
        });
        focus(at.row, Math.min(at.step, steps - 1), held && at.step >= steps);
        light(lit);
        measure();
    };
    // ───────────── hands ─────────────
    /** The stroke under way: its row, the level it gives, where it is, and what the steps were before it. */
    let stroke = null;
    const change = (row, step, level, event) => {
        const { levels: has } = lines[row];
        if ((has[step] ?? 0) === level)
            return;
        if (stroke && !stroke.was.size)
            onStroke?.("start");
        if (stroke && !stroke.was.has(step))
            stroke.was.set(step, has[step] ?? 0);
        has[step] = level;
        draw(row, step);
        onChange(row, step, level, event);
    };
    const next = (row, step) => ((lines[row].levels[step] ?? 0) + 1) % levels.length;
    const begin = (row, step, level, event) => {
        stroke = { row, level, step, was: new Map() };
        change(row, step, level, event);
    };
    /** Draws up to this step. A fast hand is seen only here and there: the steps between belong to it too. */
    const paint = (step, event) => {
        while (stroke && stroke.step !== step) {
            stroke.step += Math.sign(step - stroke.step);
            change(stroke.row, stroke.step, stroke.level, event);
        }
    };
    const end = () => {
        const drew = stroke?.was.size;
        stroke = null;
        if (drew)
            onStroke?.("end");
    };
    /** The step of a row under a pointer, or the nearest one. A stroke stays in the line where it began, and so asks for that `line`. */
    const under = (row, event, line) => {
        const box = lines[row].box.getBoundingClientRect();
        const deep = Math.ceil(steps / across);
        const place = (part, of) => Math.min(of - 1, Math.max(0, Math.floor(part * of)));
        const down = line ?? place((event.clientY - box.top) / box.height, deep);
        return Math.min(steps - 1, down * across + place((event.clientX - box.left) / box.width, across));
    };
    /** The pointer that is down. A finger draws nothing until it goes sideways or up again. */
    let hand = null;
    const down = (event) => {
        const row = lines.findIndex(({ box }) => box.contains(event.target));
        if (row < 0 || event.button || hand)
            return;
        hand = { id: event.pointerId, row, event };
        const step = under(row, event);
        // The browser would take the focus to what was pressed only if that were a button.
        event.preventDefault();
        focus(row, step, true, true);
        lines[row].box.setPointerCapture(event.pointerId);
        if (event.pointerType === "mouse")
            begin(row, step, next(row, step), event);
    };
    const move = (event) => {
        if (event.pointerId !== hand?.id)
            return;
        if (!stroke && Math.abs(event.clientX - hand.event.clientX) >= SIDEWAYS) {
            const step = under(hand.row, hand.event);
            begin(hand.row, step, next(hand.row, step), event);
        }
        if (stroke)
            paint(under(hand.row, event, Math.floor(stroke.step / across)), event);
    };
    const up = (event) => {
        if (event.pointerId !== hand?.id)
            return;
        const { row, event: first } = hand;
        if (event.type === "pointerup" && !stroke)
            begin(row, under(row, first), next(row, under(row, first)), event);
        hand = null;
        end();
    };
    // ───────────── the keyboard ─────────────
    const keydown = (event) => {
        if (event.ctrlKey || event.metaKey || event.altKey)
            return;
        const { row, step } = at;
        // A button before the steps has its own Space and Enter; only the arrows are ours there.
        const keys = step >= 0 && (spaceAndDigits || event.key === "Enter");
        if (event.key === "Escape" && stroke) {
            for (const [one, level] of stroke.was)
                change(row, one, level, event);
            end();
            // The hand is still down, and draws no more.
            hand = null;
        }
        else if (stroke) {
            return;
        }
        else if (keys && (event.key === " " || event.key === "Enter")) {
            if (!event.repeat)
                begin(row, step, next(row, step), event);
            end();
        }
        else if (keys && /^\d$/.test(event.key) && Number(event.key) < levels.length) {
            begin(row, step, Number(event.key), event);
            end();
        }
        else {
            const beside = (other) => [other, placeOf(other, step) ? step : 0];
            const to = { ArrowLeft: [row, step - 1], ArrowRight: [row, step + 1], ArrowUp: beside(row - 1), ArrowDown: beside(row + 1), Home: [row, 0], End: [row, steps - 1] }[event.key];
            if (!to)
                return;
            if (placeOf(to[0], to[1])) {
                if (event.shiftKey && step >= 0 && to[1] >= 0)
                    begin(to[0], to[1], lines[row].levels[step] ?? 0, event);
                end();
                focus(to[0], to[1]);
            }
        }
        event.preventDefault();
        // One press, one effect: Space is Play on many a page.
        event.stopPropagation();
    };
    /** A mouse or a screen reader may come to a button before the steps by itself. */
    const focusin = (event) => lines.forEach(({ head }, row) => {
        const place = head.indexOf(event.target);
        if (place >= 0)
            focus(row, place - head.length, false);
    });
    const listeners = [["pointerdown", down], ["pointermove", move], ["pointerup", up], ["pointercancel", up], ["lostpointercapture", up], ["keydown", keydown], ["focusin", focusin]];
    for (const [name, listener] of listeners)
        element.addEventListener(name, listener);
    const watch = new window.ResizeObserver(measure);
    watch.observe(element);
    build();
    return {
        set(row, step, level) {
            if (!lines[row])
                return;
            lines[row].levels[step] = Math.min(levels.length - 1, Math.max(0, level));
            draw(row, step);
        },
        light,
        shape(shape) {
            ({ steps = steps, beats = beats } = shape);
            build();
        },
        focus(row, step) { if (lines[row]?.cells[step])
            focus(row, step); },
        remove() {
            end();
            watch.disconnect();
            for (const [name, listener] of listeners)
                element.removeEventListener(name, listener);
            for (const { line } of lines)
                line.remove();
            style.remove();
        },
    };
}
return { bindSteps };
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
const meter_bridge = (() => {
/**
 * Decodes an interleaved `[peak0, rms0, peak1, rms1, ...]` `Float32Array` into `out`,
 * reusing existing objects to avoid per-frame allocations. Returns the channel count.
 */
function decodeInterleavedMeters(packed, out = []) {
    const count = Math.floor(packed.length / 2);
    for (let i = 0; i < count; i += 1) {
        const peak = packed[i * 2];
        const rms = packed[i * 2 + 1];
        if (out[i]) {
            out[i].peak = peak;
            out[i].rms = rms;
        }
        else {
            out[i] = { peak, rms };
        }
    }
    out.length = count;
    return count;
}
function copyLevels(input, out) {
    if (input instanceof Float32Array) {
        decodeInterleavedMeters(input, out);
        return;
    }
    const count = input.length;
    for (let i = 0; i < count; i += 1) {
        const entry = input[i];
        if (out[i]) {
            out[i].peak = entry.peak;
            out[i].rms = entry.rms;
        }
        else {
            out[i] = { peak: entry.peak, rms: entry.rms };
        }
    }
    out.length = count;
}
function isLevelsPayload(data) {
    return data instanceof Float32Array || Array.isArray(data);
}
/**
 * Connects a push, pull, or `MessagePort` meter source to a Glyphwork `Meter` at display rate.
 * Bursty push updates between animation frames are coalesced into a single `meter.show()` call.
 */
function connectMeterStream(meter, source, options = {}) {
    const host = options.window ?? globalThis;
    const buffer = [];
    let stopped = false;
    let pendingId = null;
    let frames = 0;
    let unsubscribe = null;
    const schedulePush = () => {
        if (stopped || pendingId !== null)
            return;
        pendingId = host.requestAnimationFrame(() => {
            pendingId = null;
            if (stopped)
                return;
            frames += 1;
            meter.show(buffer);
        });
    };
    if ("read" in source) {
        const poll = () => {
            if (stopped)
                return;
            const count = source.read(buffer);
            if (count >= 0 && count !== buffer.length)
                buffer.length = count;
            frames += 1;
            meter.show(buffer);
            if (!stopped)
                pendingId = host.requestAnimationFrame(poll);
        };
        pendingId = host.requestAnimationFrame(poll);
    }
    else if ("subscribe" in source) {
        unsubscribe = source.subscribe((levels) => {
            if (stopped)
                return;
            copyLevels(levels, buffer);
            schedulePush();
        });
    }
    else {
        const onMessage = (event) => {
            if (stopped || !isLevelsPayload(event.data))
                return;
            copyLevels(event.data, buffer);
            schedulePush();
        };
        source.addEventListener("message", onMessage);
        unsubscribe = () => source.removeEventListener("message", onMessage);
    }
    return {
        get frames() {
            return frames;
        },
        stop() {
            if (stopped)
                return;
            stopped = true;
            if (pendingId !== null) {
                host.cancelAnimationFrame(pendingId);
                pendingId = null;
            }
            if (unsubscribe) {
                unsubscribe();
                unsubscribe = null;
            }
        },
    };
}
return { decodeInterleavedMeters, connectMeterStream };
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
const waveform = (() => {
/** A view of a recording: its wave, a stretch that a hand marks, a play head, and parts with colours and cuts between them. */
const { drawWave } = wave_picture;
const STILL_PX = 6;
const [MOUSE, FINGER] = [8, 24];
const COLOURS = { line: "#aab7c6", played: "", stretch: "#8db4ee", head: "#ffb765", cut: "#f2f4f6", pointer: "#ffffff66" };
/**
 * Makes `host` a view of a wave. Its colours are style properties of the host: `--wave-line`, `--wave-stretch`, `--wave-head`,
 * `--wave-cut`, `--wave-pointer`, and `--wave-played` if what lies before the head has one of its own. The ground is the host's own background.
 */
function bindWaveform(host, on, options) {
    const { label, format, formatCut = format, bar = 0 } = options;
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
    if (on.cut)
        host.setAttribute("aria-keyshortcuts", "Alt+ArrowLeft Alt+ArrowRight");
    host.append(canvas);
    let wave = null;
    let view = [0, 1];
    let marked = null;
    let stays;
    let parts = [];
    /** Where the cut is that the keys move, until Alt is let go. */
    let nudged = null;
    let head = null;
    let pointer = null; // where the mouse is, in pixels
    const xOf = (frame, width) => ((frame - view[0]) / (view[1] - view[0])) * width;
    const inside = (frame) => Math.min(wave.frames, Math.max(0, Math.round(frame)));
    // ───────────── drawing ─────────────
    /** The wave does not change while it plays, so it is drawn once in each colour, on a canvas of its own. */
    let drawn = { key: "", pictures: new WeakMap() };
    const picture = (of, colour, width, height, dense) => {
        const key = [...view, width, height].join();
        if (drawn.key !== key)
            drawn = { key, pictures: new WeakMap() };
        if (!drawn.pictures.has(of))
            drawn.pictures.set(of, new Map());
        const pictures = drawn.pictures.get(of);
        const already = pictures.get(colour);
        if (already)
            return already;
        const made = page.createElement("canvas");
        [made.width, made.height] = [width, height];
        drawWave(of, made.getContext("2d"), { view, colour, width, height, dense, bar });
        pictures.set(colour, made);
        return made;
    };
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
        const x = (frame) => Math.round(Math.min(width, Math.max(0, xOf(frame, width))));
        const spans = [{ from: -Infinity }, ...parts].map((part, n) => ({ ...part, left: n ? x(part.from) : 0, right: n < parts.length ? x(parts[n].from) : width }));
        pen.globalAlpha = 0.14;
        for (const { colour, left, right } of spans) {
            if (!colour || right <= left)
                continue;
            pen.fillStyle = colour;
            pen.fillRect(left, 0, right - left, height);
        }
        pen.globalAlpha = 1;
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
        const strip = (of, its, left, right) => {
            if (right > left)
                pen.drawImage(picture(of, its, width, height, dense), left, 0, right - left, height, left, 0, right - left, height);
        };
        for (const { wave: of = wave, colour: its, left, right } of spans) {
            if (its)
                strip(of, its, left, right);
            else {
                strip(of, colour("played"), left, Math.min(right, played));
                strip(of, colour("line"), Math.max(left, played), right);
            }
        }
        pen.font = `600 ${13 * dense}px ${style.fontFamily}`;
        for (const { name, colour: its, left, right } of spans) {
            if (!name || pen.measureText(name).width + 14 * dense > right - left)
                continue;
            pen.fillStyle = its || colour("line");
            pen.fillText(name, left + 7 * dense, 16 * dense);
        }
        pen.fillStyle = colour("cut");
        if (on.cut)
            for (const { from } of parts) {
                if (from <= Math.max(0, view[0]) || from >= view[1])
                    continue;
                pen.fillRect(x(from), 0, thin, height);
                // Something that a thumb can find.
                pen.beginPath();
                pen.roundRect(x(from) - 4 * thin, height / 2 - 13 * dense, 9 * thin, 26 * dense, 4 * dense);
                pen.fill();
            }
        // The ends of the stretch have a grip, inside of it, if there is room for both.
        const [grip, tall] = [8 * dense, Math.min(height, 36 * dense)];
        const ends = marked && on.stretch ? marked.map((frame) => xOf(frame, width)) : [0, 0];
        pen.fillStyle = colour("stretch");
        if (ends[1] - ends[0] > 4 * grip)
            for (const left of [ends[0], ends[1] - grip]) {
                pen.beginPath();
                pen.roundRect(left, (height - tall) / 2, grip, tall, 3 * dense);
                pen.fill();
            }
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
        const name = parts.filter(({ from }) => from <= (head ?? 0)).at(-1)?.name;
        const text = wave ? format(head ?? 0) + (name ? `, ${name}` : "") + (marked ? `, marked from ${format(marked[0])} to ${format(marked[1])}` : "") + (nudged === null ? "" : `, cut at ${formatCut(nudged)}`) : "empty";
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
    /** The cut that is under the hand: the number of the part after it, or -1. */
    const cutAt = (x, reach) => {
        let [near, least] = [-1, reach];
        if (on.cut)
            parts.forEach(({ from }, n) => {
                const far = Math.abs(xOf(from, host.clientWidth) - x);
                if (from > 0 && far <= least)
                    [near, least] = [n, far];
            });
        return near;
    };
    const taken = (x, reach) => edgeAt(x, reach) >= 0 || cutAt(x, reach) >= 0;
    const reachOf = (event) => (event.pointerType === "mouse" ? MOUSE : FINGER);
    const between = (a, b) => (a < b ? [a, b] : [b, a]);
    const down = (event) => {
        if (event.button || hold || !wave?.frames)
            return;
        const x = pixel(event);
        const edge = edgeAt(x, reachOf(event));
        const cut = edge < 0 ? cutAt(x, reachOf(event)) : -1;
        host.setPointerCapture(event.pointerId);
        const at = frameAt(x);
        const far = marked ? marked[at - marked[0] < marked[1] - at ? 1 : 0] : head ?? 0;
        const more = event.shiftKey && cut < 0 && Boolean(on.stretch); // the hand has moved already: from the end that stays to here
        const from = edge >= 0 ? marked[1 - edge] : inside(more ? stays ?? far : at);
        const off = edge >= 0 ? marked[edge] - frameAt(x) : cut >= 0 ? parts[cut].from - frameAt(x) : 0;
        hold = { finger: event.pointerId, x, from, off, edge: edge >= 0, cut, moved: more };
        if (more)
            on.stretch(between(from, inside(at + off)), from);
    };
    const move = (event) => {
        const x = pixel(event);
        if (event.pointerType === "mouse") {
            pointer = x;
            host.style.cursor = hold?.edge || (hold?.cut ?? -1) >= 0 || taken(x, MOUSE) ? "ew-resize" : "";
            paint();
        }
        if (hold?.finger !== event.pointerId || (hold.cut < 0 && !on.stretch) || !wave)
            return;
        if (!hold.moved && Math.abs(x - hold.x) < STILL_PX)
            return;
        hold.moved = true;
        const to = inside(frameAt(x) + hold.off);
        if (hold.cut >= 0)
            on.cut(hold.cut, to);
        else
            on.stretch(between(hold.from, to), hold.from);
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
        if (event.cancelable && event.touches.length === 1 && taken(pixel(event.touches[0]), FINGER))
            event.preventDefault();
    };
    // ───────────── keys ─────────────
    /** The end that stays while Shift and the arrows move the other one, and the stretch that they have made. */
    let anchor = null;
    /** The cut that is nearest to a frame, or undefined. */
    const cutBy = (frame) => {
        const far = (part) => Math.abs(part.from - frame);
        return parts.filter(({ from }) => from > 0).sort((a, b) => far(a) - far(b))[0];
    };
    /** Alt and an arrow: the cut nearest to the play head goes a tenth of a step. The same one stays taken until Alt is let go. */
    const nudge = (event) => {
        const way = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
        const cut = cutBy(nudged ?? head ?? 0);
        if (!way || !on.cut || event.ctrlKey || event.metaKey || event.shiftKey)
            return;
        // Also without a cut: a browser goes back a page with these keys.
        event.preventDefault();
        event.stopPropagation();
        if (!cut || hold)
            return; // a hand has one already
        const to = inside(cut.from + way * Math.max(1, Math.round(wave.step / 10)));
        on.cut(parts.indexOf(cut), to);
        on.drop?.();
        nudged = cutBy(to)?.from ?? null; // where your application let it go
        tell();
    };
    const keydown = (event) => {
        if (event.altKey && wave?.frames)
            return nudge(event);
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
            on.stretch(anchor.from === anchor.to ? null : between(anchor.from, anchor.to), anchor.from);
            on.drop?.();
        }
        else {
            anchor = null;
            on.seek(inside(end ?? (head ?? 0) + by));
        }
        event.preventDefault();
        event.stopPropagation();
    };
    const keyup = (event) => {
        if (event.key === "Shift")
            anchor = null;
        if (event.key === "Alt")
            release();
    };
    const release = () => { nudged = null; tell(); };
    const blur = () => { anchor = null; release(); };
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
                hold = anchor = nudged = null; // the hand was on the one before
                stays = undefined;
            }
            wave = next;
            drawn.key = "";
            tell();
            paint();
        },
        look(from, to) { if (to > from)
            view = [from, to]; paint(); },
        mark(stretch, end) { marked = stretch; stays = end; tell(); paint(); },
        divide(next) { parts = next; tell(); paint(); },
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
const waveform_handles = (() => {
/** Handles over a wave, each with a name: where a sample starts and ends, where its loop begins. They lie over any picture of it. */
const STILL_PX = 3;
/** How wide a grip is to the eye, and how wide it is to the hand. */
const [GRIP, REACH] = [14, 24];
/**
 * Lays handles over `host`, which has the wave in it. Put the wave in an element of its own there: a screen reader does not look for
 * controls inside of a picture or a slider. Each grip is a slider with its name. What is between them takes no press, so the wave still does.
 */
function bindWaveformHandles(host, on, options) {
    const { format, step } = options;
    const page = host.ownerDocument;
    const window = page.defaultView;
    const layer = page.createElement("div");
    Object.assign(layer.style, { position: "absolute", inset: "0", pointerEvents: "none" });
    const placed = window.getComputedStyle(host).position === "static";
    if (placed)
        host.style.position = "relative";
    host.append(layer);
    let made = new Map();
    let frames = 0;
    let view = null;
    const shown = () => view ?? [0, frames || 1];
    const inside = (frame) => Math.min(frames, Math.max(0, Math.round(frame)));
    const inView = (frame) => frame >= shown()[0] && frame <= shown()[1];
    const make = (handle) => {
        const [line, grip, mark] = [page.createElement("div"), page.createElement("div"), page.createElement("div")];
        Object.assign(line.style, { position: "absolute", top: "0", bottom: "0", width: "2px", marginLeft: "-1px" });
        Object.assign(grip.style, { position: "absolute", width: `${REACH}px`, height: "50%", cursor: "ew-resize", touchAction: "none", userSelect: "none" });
        Object.assign(mark.style, { position: "absolute", width: `${GRIP}px`, height: "36px", maxHeight: "100%", borderRadius: "3px" });
        grip.tabIndex = 0;
        grip.setAttribute("role", "slider");
        grip.setAttribute("aria-valuemin", "0");
        grip.append(mark);
        line.append(grip);
        layer.append(line);
        return { handle, line, grip, mark };
    };
    const place = (one) => {
        const { handle: { name, at, colour = "var(--wave-handle, #8db4ee)", grip: end = "top", side = "after" }, line, grip, mark } = one;
        const [from, to] = shown();
        const seen = inView(at);
        line.style.left = `${((at - from) / (to - from)) * 100}%`;
        line.style.background = mark.style.background = colour;
        // Out of view it can still be reached with the Tab key, and no hand can take it by mistake.
        line.style.opacity = seen ? "1" : "0";
        grip.style.pointerEvents = seen ? "auto" : "none";
        // Out of view it must not make the page wider either.
        if (!seen)
            line.style.left = at < from ? "0%" : "100%";
        Object.assign(grip.style, end === "top" ? { top: "0", bottom: "" } : { top: "", bottom: "0" }, side === "after" ? { left: "0", right: "" } : { left: "", right: "0" });
        Object.assign(mark.style, end === "top" ? { top: "0", bottom: "" } : { top: "", bottom: "0" }, side === "after" ? { left: "0", right: "" } : { left: "", right: "0" });
        for (const [what, value] of [["aria-label", name], ["aria-valuemax", String(frames)], ["aria-valuenow", String(Math.round(at))], ["aria-valuetext", format(at)]]) {
            if (grip.getAttribute(what) !== value)
                grip.setAttribute(what, value);
        }
    };
    // ───────────── hands ─────────────
    let hold = null;
    const pixelsOf = (frame) => { const [from, to] = shown(); return ((frame - from) / (to - from)) * host.clientWidth; };
    const frameAt = (x) => { const [from, to] = shown(); return from + (x / Math.max(1, host.clientWidth)) * (to - from); };
    const pixel = (event) => event.clientX - host.getBoundingClientRect().left;
    const by = (target) => [...made.values()].find(({ grip, mark }) => grip === target || mark === target);
    /** Where two grips lie on each other the nearer one is meant, and not the one that was made last. */
    const meant = (hit, x) => {
        const far = ({ handle: { at, side } }) => Math.abs(pixelsOf(at) + (side === "before" ? -GRIP : GRIP) / 2 - x);
        const near = [...made.values()].filter((one) => (one.handle.grip ?? "top") === (hit.handle.grip ?? "top") && inView(one.handle.at));
        return near.reduce((best, one) => (far(one) < far(best) ? one : best), hit);
    };
    const down = (event) => {
        const hit = by(event.target);
        if (!hit)
            return;
        // The wave below and the page do not hear of it.
        event.stopPropagation();
        if (event.button || hold)
            return;
        const x = pixel(event);
        const one = meant(hit, x);
        one.grip.setPointerCapture(event.pointerId);
        hold = { id: one.handle.id, finger: event.pointerId, x, off: one.handle.at - frameAt(x), moved: false };
    };
    const move = (event) => {
        if (hold?.finger !== event.pointerId)
            return;
        event.stopPropagation();
        const x = pixel(event);
        if (!hold.moved) {
            if (Math.abs(x - hold.x) < STILL_PX)
                return;
            hold.moved = true;
            on.grab?.(hold.id);
        }
        on.move(hold.id, inside(frameAt(x) + hold.off));
    };
    const end = (event) => {
        if (hold?.finger !== event.pointerId)
            return;
        event.stopPropagation();
        const { id, moved } = hold;
        hold = null;
        if (moved)
            (event.type === "pointerup" ? on.drop : on.cancel)?.call(on, id);
    };
    // ───────────── keys ─────────────
    const reveal = (id) => {
        const at = made.get(id)?.handle.at;
        if (at !== undefined && !inView(at))
            on.reveal?.(id, at);
    };
    const keydown = (event) => {
        const one = by(event.target);
        if (!one || event.ctrlKey || event.metaKey || event.altKey)
            return;
        const { id, at } = one.handle;
        if (event.key === "Escape") {
            if (!hold)
                return;
            const { id: held, moved } = hold;
            hold = null;
            if (moved)
                on.cancel?.(held);
        }
        else {
            const small = event.shiftKey ? Math.max(1, Math.round(step / 10)) : step;
            const go = { ArrowLeft: -small, ArrowDown: -small, ArrowRight: small, ArrowUp: small, PageDown: -10 * step, PageUp: 10 * step }[event.key];
            const last = { Home: 0, End: frames }[event.key];
            if (go === undefined && last === undefined)
                return;
            if (!hold) { // a hand has one already
                const to = inside(last ?? at + go);
                if (to !== at) {
                    on.grab?.(id);
                    on.move(id, to);
                    on.drop?.(id);
                    reveal(id);
                }
            }
        }
        event.preventDefault();
        event.stopPropagation();
    };
    const focus = (event) => { const one = by(event.target); if (one && !hold)
        reveal(one.handle.id); };
    const listeners = [
        ["pointerdown", down], ["pointermove", move], ["pointerup", end], ["pointercancel", end], ["lostpointercapture", end], ["keydown", keydown], ["focusin", focus],
    ];
    for (const [name, listener] of listeners)
        layer.addEventListener(name, listener);
    return {
        show(handles, length) {
            frames = length;
            const before = made;
            // The same element stays for the same handle: the hand and the focus are on it.
            made = new Map(handles.map((handle) => [handle.id, Object.assign(before.get(handle.id) ?? make(handle), { handle })]));
            for (const [id, { line }] of before)
                if (!made.has(id))
                    line.remove();
            if (hold && !made.has(hold.id))
                hold = null;
            for (const one of made.values())
                place(one);
        },
        look(from, to) { if (to > from)
            view = [from, to]; for (const one of made.values())
            place(one); },
        remove() {
            for (const [name, listener] of listeners)
                layer.removeEventListener(name, listener);
            hold = null;
            layer.remove();
            if (placed)
                host.style.position = "";
        },
    };
}
return { bindWaveformHandles };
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
return { ...slider, ...keyboard, ...scale, ...knob, ...line, ...pan, ...place, ...piano_roll, ...fader, ...steps, ...transport, ...meter, ...meter_bridge, ...curve, ...waveform, ...waveform_display, ...waveform_handles, isStemAudiblyActive, triggerPadStatus, downsamplePeaks, linearToDbfs, meterFillRatio, formatTransport };
})();
return index;
})();
