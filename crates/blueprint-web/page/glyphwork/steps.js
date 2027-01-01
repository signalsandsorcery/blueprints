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
return { ...scale, ...steps };
})());
