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
return { ...scale, ...waveform_handles };
})());
