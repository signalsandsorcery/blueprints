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
const place = (() => {
/** The place as bar, beat and, when it is not on a beat, how much of one. All count from 1. */
function placeName(tick, { beat, beats }) {
    const whole = Math.floor(tick / beat);
    const rest = (tick - whole * beat) / beat;
    return `bar ${Math.floor(whole / beats) + 1}, beat ${(whole % beats) + 1}${rest ? ` and ${Number(rest.toFixed(2))}` : ""}`;
}
return { placeName };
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
return { ...scale, ...place, ...piano_roll };
})());
