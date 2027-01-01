//! What the blueprints' web pages share.
//!
//! - [`Lights`], for the worklet: which step begins on which frame, told to the page a little ahead of the audio.
//! - [`saving`], for the page's own instance of an engine: what is heard as a WAV file, made a piece at a time.
//! - `build`, for your computer: a web crate and its `page/` folder as one HTML file.
//! - `page/`, the scripts every page starts with: `sound.js` (starting the sound, and the clock of what is *heard*),
//!   `worklet.js` (running an engine in an AudioWorklet), `test.js` (measuring both in the browser) and `slider.js`
//!   (Glyphwork's slider, a copy).
//! - `page/stand-in.js`, which every `test.html` begins with: a test page opens no real microphone and no real MIDI
//!   device.
//! - `page/glyphwork/`, a file for each of Glyphwork's widgets, for a page that names `Glyphwork`: it gets those that it
//!   names, in place of the slider alone. `page/glyphwork.js` is all of it, for a page that uses more than the widgets.
//!   They are copies that nobody edits, see `page/glyphwork.from`.
//! - `page/file.js`, for a page that opens a person's files: it asks a file's size before its bytes. `page/drop.js` takes
//!   files that are dragged onto the page, and `page/save.js` gives a person one. A page has them by calling them, and its
//!   `test.html` has `page/save-test.js` then: it reads such a file, and asks whether the page would let itself be left.

#[cfg(not(target_family = "wasm"))]
pub mod build;
pub mod saving;

/// The step [`Lights`] gives when nothing plays.
pub const DARK: i32 = -1;

/// Frames looked at in one go. Every step must be longer than this.
const STRIDE: u64 = 128;

/// Finds the steps that are about to begin, so that the page can light each one when it is heard.
///
/// The page is told early because its thread can be busy just when a step sounds.
#[derive(Clone, Copy, Debug)]
pub struct Lights {
    step: i32,
    frame: u64,
    announced: u64,
}

impl Default for Lights {
    fn default() -> Lights {
        Lights {
            step: DARK,
            frame: 0,
            announced: 0,
        }
    }
}

impl Lights {
    /// The step announced last, or [`DARK`].
    pub fn step(&self) -> i32 {
        self.step
    }

    /// The frame that step begins on. After [`Lights::take_back`], the frame from which steps are announced again.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Go to the next step that begins before frame `until`. True if there is one: call it until it says false.
    /// `step_at` says which step sounds on a frame, or [`DARK`].
    pub fn next(&mut self, until: u64, step_at: impl Fn(u64) -> i32) -> bool {
        while self.announced < until {
            // Steps are longer than this many frames, so there is at most one change in them.
            let end = until.min(self.announced + STRIDE);
            let step = step_at(end - 1);
            if step == self.step {
                self.announced = end;
                continue;
            }
            // Find its frame by halving.
            let (mut low, mut high) = (self.announced, end - 1);
            while low < high {
                let middle = low + (high - low) / 2;
                if step_at(middle) == step {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            (self.step, self.frame, self.announced) = (step, low, low + 1);
            return true;
        }
        false
    }

    /// A change is about to be made that is heard from frame `from` on, so steps announced from there may be wrong.
    /// They are announced again. Call it *before* the change, while `step_at` still answers for the frames before it.
    ///
    /// Two changes can come before anything is rendered between them. Then the second takes nothing back, and
    /// `step_at` is not asked: the first change is made by then, and after a Stop an engine may say of every frame
    /// that nothing plays, also of those before the Stop. The light would never be told to go out.
    pub fn take_back(&mut self, from: u64, step_at: impl Fn(u64) -> i32) {
        if from < self.announced {
            self.step = from.checked_sub(1).map_or(DARK, step_at);
            self.announced = from;
        }
        self.frame = self.announced;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(lights: &mut Lights, until: u64, step_at: impl Fn(u64) -> i32) -> Vec<(i32, u64)> {
        let mut seen = Vec::new();
        while lights.next(until, &step_at) {
            seen.push((lights.step(), lights.frame()));
        }
        seen
    }

    #[test]
    fn every_step_is_announced_once_on_its_frame_however_far_ahead_one_asks() {
        let step_at = |frame: u64| {
            if frame < 100 {
                DARK
            } else {
                ((frame - 100) / 777) as i32
            }
        };
        let expected: Vec<_> = (0..10).map(|n| (n, 100 + 777 * n as u64)).collect();
        let until = 100 + 777 * 10;
        assert_eq!(all(&mut Lights::default(), until, step_at), expected);
        let mut lights = Lights::default();
        let bit_by_bit: Vec<_> = (1..=until)
            .flat_map(|until| all(&mut lights, until, step_at))
            .collect();
        assert_eq!(bit_by_bit, expected);
    }

    #[test]
    fn a_change_takes_back_only_what_comes_after_it() {
        let slow = |frame: u64| (frame / 1000) as i32;
        let mut lights = Lights::default();
        assert_eq!(all(&mut lights, 2500, slow).last(), Some(&(2, 2000)));
        lights.take_back(1500, slow);
        assert_eq!((lights.step(), lights.frame()), (1, 1500));
        // From frame 1500 on, twice as fast.
        let fast =
            |frame: u64| ((frame.max(1500) - 1500) / 500) as i32 + (frame / 1000).min(1) as i32;
        assert_eq!(all(&mut lights, 2600, fast), [(2, 2000), (3, 2500)]);
    }

    #[test]
    fn a_second_change_before_anything_is_rendered_does_not_ask_about_the_past() {
        let plays = |frame: u64| (frame / 1000) as i32;
        // After its Stop this engine says of every frame that nothing plays.
        let stopped = |_: u64| DARK;
        let mut lights = Lights::default();
        assert_eq!(all(&mut lights, 2500, plays).last(), Some(&(2, 2000)));
        // Stop, heard from frame 2300 on.
        lights.take_back(2300, plays);
        assert_eq!((lights.step(), lights.frame()), (2, 2300));
        // Another change at once, and one that is heard later still: neither takes anything back.
        for from in [2300, 2400] {
            lights.take_back(from, stopped);
            assert_eq!((lights.step(), lights.frame()), (2, 2300));
        }
        // The light is told to go out, on the frame of the Stop.
        assert_eq!(all(&mut lights, 2600, stopped), [(DARK, 2300)]);
        // A change that reaches back over what was announced since asks, as before.
        lights.take_back(2450, stopped);
        assert_eq!((lights.step(), lights.frame()), (DARK, 2450));
        assert_eq!(all(&mut lights, 2600, stopped), []);
    }
}
