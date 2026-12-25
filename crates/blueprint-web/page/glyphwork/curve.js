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
return { ...scale, ...place, ...curve };
})());
