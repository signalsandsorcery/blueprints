//! What the hands on a mixer can set.

/// The number of tracks.
pub const TRACKS: usize = 8;
/// A fader at its lowest is silent.
pub const OFF: f32 = cantrips::gain::MIN_DB;
/// A fader at its highest, in dB.
pub const TOP: f32 = 6.0;

/// What sits in a track's one insert, before the fader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Insert {
    /// Nothing: the sound passes as it is.
    #[default]
    Nothing,
    /// A low-pass filter: the highs go.
    Dark,
    /// A high-pass filter: the lows go.
    Thin,
    /// A compressor: what is loud and what is quiet come closer.
    Squeeze,
    /// One short echo, close behind the sound.
    Slap,
    /// A compressor that listens to the kick: with each beat of it the sound steps aside.
    Duck,
}

impl Insert {
    /// All of them, with their names.
    pub const ALL: [(Insert, &'static str); 6] = [
        (Insert::Nothing, "Nothing"),
        (Insert::Dark, "Dark"),
        (Insert::Thin, "Thin"),
        (Insert::Squeeze, "Squeeze"),
        (Insert::Slap, "Slap"),
        (Insert::Duck, "Duck"),
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        Insert::ALL[self as usize].1
    }
}

/// One track's strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    /// The fader, in dB. [`OFF`] is silent.
    pub level_db: f32,
    /// From −1, left, to 1, right.
    pub pan: f32,
    /// How much of it goes to the echo, in dB, after the fader.
    pub echo_db: f32,
    /// How much of it goes to the room, in dB, after the fader.
    pub room_db: f32,
    /// What it passes through before its fader.
    pub insert: Insert,
    /// Silent.
    pub mute: bool,
    /// Only the tracks with solo are heard, if there are any.
    pub solo: bool,
}

impl Strip {
    /// In the middle, at its own level, with no sends.
    pub const FLAT: Strip = Strip {
        level_db: 0.0,
        pan: 0.0,
        echo_db: OFF,
        room_db: OFF,
        insert: Insert::Nothing,
        mute: false,
        solo: false,
    };
}

/// The whole mixer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The tracks, from the left.
    pub strips: [Strip; TRACKS],
    /// The fader for all of it, in dB.
    pub master_db: f32,
}

impl Settings {
    /// Every fader at 0 dB and everything in the middle: where mixing begins.
    pub const FLAT: Settings = Settings {
        strips: [Strip::FLAT; TRACKS],
        master_db: -6.0,
    };

    /// A mix of the eight tracks to compare with.
    pub const OURS: Settings = {
        const fn strip(
            level_db: f32,
            pan: f32,
            echo_db: f32,
            room_db: f32,
            insert: Insert,
        ) -> Strip {
            Strip {
                level_db,
                pan,
                echo_db,
                room_db,
                insert,
                mute: false,
                solo: false,
            }
        }
        Settings {
            strips: [
                strip(-4.0, 0.0, OFF, OFF, Insert::Squeeze),
                strip(-7.0, 0.05, -26.0, -10.0, Insert::Nothing),
                strip(-17.0, 0.45, OFF, -18.0, Insert::Thin),
                strip(-10.0, 0.0, OFF, OFF, Insert::Duck),
                strip(-12.0, -0.35, -20.0, -10.0, Insert::Nothing),
                strip(-15.0, 0.3, OFF, -4.0, Insert::Dark),
                strip(-14.0, -0.65, -9.0, -12.0, Insert::Nothing),
                strip(-9.0, 0.1, -12.0, -9.0, Insert::Slap),
            ],
            master_db: -2.0,
        }
    };

    /// The same settings with every number where its knob can stand: levels from [`OFF`] to [`TOP`], pan from −1 to 1.
    /// A level that is no number is [`OFF`], and such a pan is the middle.
    pub fn held(&self) -> Settings {
        let level = |db: f32| if db.is_nan() { OFF } else { db.clamp(OFF, TOP) };
        let pan = |pan: f32| {
            if pan.is_nan() {
                0.0
            } else {
                pan.clamp(-1.0, 1.0)
            }
        };
        Settings {
            strips: self.strips.map(|strip| Strip {
                level_db: level(strip.level_db),
                pan: pan(strip.pan),
                echo_db: level(strip.echo_db),
                room_db: level(strip.room_db),
                ..strip
            }),
            master_db: level(self.master_db),
        }
    }

    /// The level at which a track is heard, with mute and solo.
    pub fn heard_db(&self, track: usize) -> f32 {
        let strip = &self.strips[track];
        let others = self.strips.iter().any(|s| s.solo);
        if strip.mute || (others && !strip.solo) {
            OFF
        } else {
            strip.level_db
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_insert_is_found_by_its_number() {
        for (number, (insert, name)) in Insert::ALL.into_iter().enumerate() {
            assert_eq!((insert as usize, insert.name()), (number, name));
        }
    }

    #[test]
    fn a_number_outside_its_range_is_brought_in() {
        let mut wild = Settings::OURS;
        wild.strips[0].level_db = 40.0;
        wild.strips[1].level_db = f32::NAN;
        wild.strips[2].pan = -7.0;
        wild.strips[3].pan = f32::NAN;
        wild.strips[4].echo_db = f32::INFINITY;
        wild.strips[5].room_db = f32::NEG_INFINITY;
        wild.master_db = f32::NAN;
        let held = wild.held();
        let levels = held.strips.map(|s| (s.level_db, s.echo_db, s.room_db));
        assert_eq!((levels[0].0, levels[1].0), (TOP, OFF));
        assert_eq!((held.strips[2].pan, held.strips[3].pan), (-1.0, 0.0));
        assert_eq!((levels[4].1, levels[5].2, held.master_db), (TOP, OFF, OFF));
        // What was in its range stays as it was, and so do the things that are not numbers.
        assert_eq!(Settings::OURS.held(), Settings::OURS);
        assert_eq!(held.strips[6], Settings::OURS.strips[6]);
        assert_eq!(held.strips[0].insert, Settings::OURS.strips[0].insert);
    }

    #[test]
    fn mute_wins_over_solo_and_solo_over_the_others() {
        let mut settings = Settings::FLAT;
        let heard = |s: &Settings| {
            (0..TRACKS)
                .filter(|t| s.heard_db(*t) > OFF)
                .collect::<Vec<_>>()
        };
        settings.strips[3].mute = true;
        assert_eq!(heard(&settings), [0, 1, 2, 4, 5, 6, 7]);
        settings.strips[2].solo = true;
        settings.strips[3].solo = true;
        assert_eq!(heard(&settings), [2]);
        settings.strips[2].solo = false;
        assert_eq!(heard(&settings), [0usize; 0]);
    }
}
