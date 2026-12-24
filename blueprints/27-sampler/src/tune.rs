//! Four bars to hear a sound with: a chord for each bar, and a melody over it.

/// One note: the eighth it begins on, how many eighths it lasts, and its key.
type Note = (usize, usize, u8);

/// The notes, by their beginning.
const NOTES: [Note; 29] = [
    (0, 8, 48),
    (0, 8, 64),
    (0, 3, 67),
    (3, 1, 69),
    (4, 2, 72),
    (6, 2, 71),
    (8, 8, 45),
    (8, 8, 60),
    (8, 3, 64),
    (11, 1, 67),
    (12, 3, 69),
    (15, 1, 67),
    (16, 8, 41),
    (16, 8, 57),
    (16, 3, 65),
    (19, 1, 67),
    (20, 2, 69),
    (22, 1, 72),
    (23, 1, 69),
    (24, 8, 43),
    (24, 8, 59),
    (24, 2, 67),
    (26, 2, 62),
    (28, 1, 65),
    (29, 1, 64),
    (30, 2, 62),
    (8, 8, 48),
    (16, 8, 48),
    (24, 8, 50),
];
/// Its length in eighths.
const EIGHTHS: usize = 32;
/// Quarters in a minute.
const TEMPO: usize = 92;
/// The most keys that are down at once.
pub const HAND: usize = 5;

/// A key that goes down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// The frame, from the beginning of the tune.
    pub frame: usize,
    /// Down, or up.
    pub down: bool,
    /// The key.
    pub key: u8,
}

/// The tune at a sample rate: what happens, in order, and its length in frames. Where one key goes up and another one down
/// on the same frame, up is first.
pub fn events(rate: u32) -> (Vec<Event>, usize) {
    let frame = |eighth: usize| eighth * 30 * rate as usize / TEMPO;
    let mut events: Vec<Event> = NOTES
        .iter()
        .flat_map(|(from, long, key)| {
            [(true, *from), (false, from + long)].map(|(down, at)| Event {
                frame: frame(at),
                down,
                key: *key,
            })
        })
        .collect();
    events.sort_by_key(|event| (event.frame, event.down, event.key));
    (events, frame(EIGHTHS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_goes_up_again_before_it_goes_down_and_a_hand_can_hold_them() {
        let (events, length) = events(48_000);
        let mut down = Vec::new();
        for event in &events {
            assert!(event.frame <= length);
            if event.down {
                assert!(!down.contains(&event.key), "{event:?}");
                down.push(event.key);
                assert!(down.len() <= HAND, "{event:?}");
            } else {
                down.retain(|key| *key != event.key);
            }
        }
        assert!(down.is_empty());
    }
}
