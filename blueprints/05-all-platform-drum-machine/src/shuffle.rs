//! Shuffle: another sound of the same kind for a pad, and the way back.
//!
//! This only chooses numbers. [`Control::choose`](crate::engine::Control::choose) makes them heard.

use crate::kit::{PADS, SAMPLES, Sounds};

/// A sound does not come back until this many others have been on its pad.
const RECENT: usize = 4;
/// How many choices can be undone.
const UNDO: usize = 50;

/// The sounds that are on, those that were, and a source of chance.
#[derive(Clone, Debug)]
pub struct Shuffle {
    sounds: Sounds,
    /// For each pad the sounds heard last, the oldest first. The one that is on is the last.
    recent: [[u8; RECENT]; PADS],
    before: Vec<Sounds>,
    chance: u32,
}

impl Shuffle {
    /// Start from these sounds. The same seed gives the same choices.
    pub fn new(sounds: Sounds, seed: u32) -> Shuffle {
        Shuffle {
            sounds,
            recent: sounds.map(|on| [on; RECENT]),
            before: Vec::new(),
            chance: seed | 1,
        }
    }

    /// The sounds that are on.
    pub fn sounds(&self) -> Sounds {
        self.sounds
    }

    /// Give one pad another sample: not the one that is on, and none of the last few.
    pub fn pad(&mut self, pad: usize) -> Sounds {
        let mut next = self.sounds;
        next[pad] = self.another(pad);
        self.choose(next)
    }

    /// Give every pad another sample.
    pub fn all(&mut self) -> Sounds {
        let next = std::array::from_fn(|pad| self.another(pad));
        self.choose(next)
    }

    /// Put these sounds on, a named kit for example.
    pub fn choose(&mut self, next: Sounds) -> Sounds {
        if next != self.sounds {
            if self.before.len() == UNDO {
                self.before.remove(0);
            }
            self.before.push(self.sounds);
            self.put_on(next);
        }
        self.sounds
    }

    /// Back to the sounds before the last choice. `None` if there is nothing to undo.
    pub fn undo(&mut self) -> Option<Sounds> {
        let sounds = self.before.pop()?;
        self.put_on(sounds);
        Some(sounds)
    }

    fn put_on(&mut self, sounds: Sounds) {
        for (recent, (was, on)) in self.recent.iter_mut().zip(self.sounds.iter().zip(sounds)) {
            if *was != on {
                recent.rotate_left(1);
                recent[RECENT - 1] = on;
            }
        }
        self.sounds = sounds;
    }

    fn another(&mut self, pad: usize) -> u8 {
        let fresh = |n: &u8| !self.recent[pad].contains(n);
        let mut left = (1..=SAMPLES as u8).filter(fresh);
        // xorshift: small, and the same on every platform.
        self.chance ^= self.chance << 13;
        self.chance ^= self.chance >> 17;
        self.chance ^= self.chance << 5;
        let count = left.clone().count();
        left.nth(self.chance as usize % count.max(1))
            .unwrap_or(self.sounds[pad])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::KITS;

    #[test]
    fn a_pad_gets_another_sample_that_was_not_heard_lately_and_the_others_keep_theirs() {
        let mut shuffle = Shuffle::new(KITS[0].1, 7);
        let mut heard = vec![1];
        for _ in 0..500 {
            let sounds = shuffle.pad(3);
            assert!((1..=8).contains(&sounds[3]));
            let lately = &heard[heard.len().saturating_sub(RECENT)..];
            assert!(!lately.contains(&sounds[3]), "{} in {lately:?}", sounds[3]);
            heard.push(sounds[3]);
            assert!((0..PADS).all(|pad| pad == 3 || sounds[pad] == 1));
        }
        assert!((1..=8).all(|n| heard.iter().filter(|h| **h == n).count() > 30));
    }

    #[test]
    fn shuffle_all_changes_every_pad_and_undo_goes_back_step_by_step() {
        let mut shuffle = Shuffle::new(KITS[3].1, 1);
        let mut seen = vec![shuffle.sounds()];
        for turn in 0..30 {
            let now = if turn % 3 == 0 {
                shuffle.pad(turn % PADS)
            } else {
                let now = shuffle.all();
                assert!((0..PADS).all(|pad| now[pad] != seen[turn][pad]));
                now
            };
            seen.push(now);
        }
        seen.pop();
        while let Some(sounds) = seen.pop() {
            assert_eq!(shuffle.undo(), Some(sounds));
        }
        assert_eq!(shuffle.undo(), None);
    }
}
