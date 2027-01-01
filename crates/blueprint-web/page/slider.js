// Glyphwork's slider, compiled from TypeScript with nothing changed but the word `export`. It is copied because the package
// has not been published yet. Source: https://github.com/signalsandsorcery/glyphwork-audio-ui, src/slider.ts at commit
// bcb0cdde2679173bd5b71ace4ce6fc293420b677, MIT license.

/**
 * A slider: the browser's own range input, with its value as text beside it.
 * The input keeps what the browser gives it: arrow, Page, Home and End keys, touch, and its role for screen readers.
 */
/** Two presses this close in time are one double press. */
const DOUBLE_MS = 350;
/**
 * Makes `input`, an `<input type="range">` with its `min`, `max` and `step`, a slider that writes its value to `output`.
 * How far it is filled is the style property `--fill`, from 0% to 100%, for the track's background.
 */
function bindSlider(input, output, options) {
    const { unit, home, format = String, onInput } = options;
    const show = (value) => {
        input.value = String(value);
        // The input keeps the value within its range and on its steps.
        const kept = Number(input.value);
        const [min, max] = [Number(input.min || 0), Number(input.max || 100)];
        input.style.setProperty("--fill", `${max > min ? (100 * (kept - min)) / (max - min) : 0}%`);
        const small = input.ownerDocument.createElement("small");
        small.textContent = unit;
        output.replaceChildren(`${format(kept)} `, small);
        input.setAttribute("aria-valuetext", `${format(kept)} ${unit}`);
    };
    const choose = (value) => {
        show(value);
        onInput(Number(input.value));
    };
    input.addEventListener("input", () => choose(Number(input.value)));
    if (home !== undefined) {
        // By pointers and not by "dblclick" or "click": a finger on a range input makes neither. A press that dragged is no press.
        let last = { at: -Infinity, x: 0 };
        let down = 0;
        input.addEventListener("pointerdown", (event) => { down = event.clientX; });
        input.addEventListener("pointerup", (event) => {
            const still = Math.abs(event.clientX - down) < 6;
            const again = still && event.timeStamp - last.at < DOUBLE_MS && Math.abs(event.clientX - last.x) < 24;
            last = again || !still ? { at: -Infinity, x: 0 } : { at: event.timeStamp, x: event.clientX };
            if (again)
                choose(home);
        });
    }
    show(Number(input.value));
    return { show };
}
