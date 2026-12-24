//! The four pedals: which `cantrips` processor each one is, and what its knobs do to it.

use cantrips::biquad::{BiquadConfig, BiquadMode};
use cantrips::compressor::{Compressor, CompressorConfig};
use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::drive::{Drive, DriveConfig};
use cantrips::eq::Equalizer;

/// The most knobs a pedal has.
pub const KNOBS: usize = 3;
/// How a pedal is set: 1 if it is on, else 0, and then its knobs.
pub type Settings = [f32; KNOBS + 1];
/// A pedal that is switched fades for this long, in seconds.
const SWITCH: f64 = 0.005;

/// A pedal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Makes loud and quiet more alike.
    Squeeze,
    /// Clips the sound, round and warm.
    Drive,
    /// Bass, middle and treble.
    Tone,
    /// Repeats what it hears.
    Echo,
}

/// A knob: what it says, and how far it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    /// Its name.
    pub name: &'static str,
    /// The unit of its numbers.
    pub unit: &'static str,
    /// The least it can be set to.
    pub least: f32,
    /// The most.
    pub most: f32,
    /// Where it stands at first.
    pub home: f32,
}

const fn knob(name: &'static str, unit: &'static str, least: f32, most: f32, home: f32) -> Knob {
    Knob {
        name,
        unit,
        least,
        most,
        home,
    }
}

impl Kind {
    /// All of them, in the order in which the board begins.
    pub const ALL: [Kind; 4] = [Kind::Squeeze, Kind::Drive, Kind::Tone, Kind::Echo];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Squeeze => "Squeeze",
            Kind::Drive => "Drive",
            Kind::Tone => "Tone",
            Kind::Echo => "Echo",
        }
    }

    /// Its knobs, from left to right.
    pub fn knobs(self) -> &'static [Knob] {
        match self {
            Kind::Squeeze => {
                const {
                    &[
                        knob("Squeeze", "%", 0.0, 100.0, 50.0),
                        knob("Level", "dB", 0.0, 24.0, 6.0),
                    ]
                }
            }
            Kind::Drive => {
                const {
                    &[
                        knob("Drive", "dB", 0.0, 48.0, 28.0),
                        knob("Tone", "Hz", 500.0, 12_000.0, 3_500.0),
                        knob("Level", "dB", -40.0, 0.0, -14.0),
                    ]
                }
            }
            Kind::Tone => {
                const {
                    &[
                        knob("Bass", "dB", -15.0, 15.0, 0.0),
                        knob("Middle", "dB", -15.0, 15.0, 0.0),
                        knob("Treble", "dB", -15.0, 15.0, 3.0),
                    ]
                }
            }
            Kind::Echo => {
                const {
                    &[
                        knob("Time", "ms", 60.0, 800.0, 450.0),
                        knob("Repeats", "%", 0.0, 90.0, 40.0),
                        knob("Mix", "%", 0.0, 60.0, 35.0),
                    ]
                }
            }
        }
    }

    /// Switched on, with every knob where it stands at first.
    pub fn home(self) -> Settings {
        let mut settings = [0.0; KNOBS + 1];
        settings[0] = 1.0;
        for (value, knob) in settings[1..].iter_mut().zip(self.knobs()) {
            *value = knob.home;
        }
        settings
    }

    /// The nearest value that a setting can have. `index` 0 is the switch.
    pub fn in_range(self, index: usize, value: f32) -> f32 {
        let Some(knob) = index.checked_sub(1).and_then(|n| self.knobs().get(n)) else {
            return if value >= 0.5 { 1.0 } else { 0.0 };
        };
        if value.is_nan() {
            knob.home
        } else {
            value.clamp(knob.least, knob.most)
        }
    }
}

/// The processor in the box.
#[derive(Debug)]
enum Effect {
    Squeeze(Box<Compressor>),
    Drive(Box<Drive>),
    Tone(Box<Equalizer>),
    Echo(Box<StereoDelay>),
}

fn squeeze(set: &Settings) -> (f32, f32) {
    (-6.0 - 0.34 * set[1], set[2])
}

fn drive(set: &Settings) -> DriveConfig {
    DriveConfig {
        drive_db: set[1],
        tone_hz: set[2],
        level_db: set[3],
    }
}

fn tone(set: &Settings) -> [BiquadConfig; 3] {
    let [bass, middle, treble] = [set[1], set[2], set[3]].map(f64::from);
    let band = |mode, freq_hz| BiquadConfig {
        mode,
        freq_hz,
        q: 0.7,
    };
    [
        band(BiquadMode::LowShelf { gain_db: bass }, 200.0),
        band(BiquadMode::Peak { gain_db: middle }, 800.0),
        band(BiquadMode::HighShelf { gain_db: treble }, 2_500.0),
    ]
}

fn echo(set: &Settings, rate: u32) -> DelayConfig {
    DelayConfig {
        delay_samples: (f64::from(set[1]) * f64::from(rate) / 1000.0) as usize,
        feedback: set[2] / 100.0,
        damping: 0.35,
        mix: set[3] / 100.0,
    }
}

/// A pedal at work. It allocates when it is made, and never after that.
#[derive(Debug)]
pub struct Pedal {
    rate: u32,
    effect: Effect,
    settings: Settings,
    /// How much the switch lets through, 0 to 1, and its change from frame to frame.
    open: f32,
    step: f32,
    dry: [Vec<f32>; 2],
}

impl Pedal {
    /// A pedal for blocks of at most `block` frames in stereo.
    pub fn new(kind: Kind, settings: &Settings, rate: u32, block: usize) -> Pedal {
        let rate = rate.clamp(8_000, 192_000);
        // Neither the rate nor the two channels can be refused.
        let effect = match kind {
            Kind::Squeeze => {
                let (threshold_db, output_gain_db) = squeeze(settings);
                let mut config = CompressorConfig::new();
                (config.threshold_db, config.output_gain_db) = (threshold_db, output_gain_db);
                (config.attack_ms, config.release_ms) = (8.0, 160.0);
                Effect::Squeeze(Box::new(
                    Compressor::new(rate, 2, config).expect("a valid rate"),
                ))
            }
            Kind::Drive => Effect::Drive(Box::new(
                Drive::new(rate, 2, drive(settings)).expect("a valid rate"),
            )),
            Kind::Tone => Effect::Tone(Box::new(
                Equalizer::new(rate, 2, &tone(settings)).expect("a valid rate"),
            )),
            // Room for the longest time its knob can ask for.
            Kind::Echo => Effect::Echo(Box::new(StereoDelay::new(
                rate as usize,
                echo(settings, rate),
            ))),
        };
        Pedal {
            rate,
            effect,
            settings: *settings,
            open: settings[0],
            step: (1.0 / (SWITCH * f64::from(rate))) as f32,
            dry: [vec![0.0; block], vec![0.0; block]],
        }
    }

    /// Set its switch and its knobs. Everything glides.
    pub fn set(&mut self, settings: &Settings) {
        if self.settings == *settings {
            return;
        }
        self.settings = *settings;
        match &mut self.effect {
            Effect::Squeeze(compressor) => {
                let (threshold, level) = squeeze(settings);
                compressor.set_threshold_db(threshold);
                compressor.set_output_gain_db(level);
            }
            Effect::Drive(processor) => processor.set_config(drive(settings)),
            Effect::Tone(equalizer) => {
                for (band, config) in tone(settings).into_iter().enumerate() {
                    // The three bands are there, and stay the kind of filter they are.
                    let _ = equalizer.set_band(band, config);
                }
            }
            Effect::Echo(delay) => delay.set_config(echo(settings, self.rate)),
        }
    }

    fn work(&mut self, left: &mut [f32], right: &mut [f32]) {
        // The two sides are always two and as long as each other, so nothing is refused.
        let _ = match &mut self.effect {
            Effect::Squeeze(compressor) => compressor.process(&mut [left, right]).ok(),
            Effect::Drive(processor) => processor.process(&mut [left, right]).ok(),
            Effect::Tone(equalizer) => equalizer.process(&mut [left, right]).ok(),
            Effect::Echo(delay) => {
                delay.process_block(left, right);
                Some(())
            }
        };
    }

    /// Forget what it has heard.
    fn reset(&mut self) {
        match &mut self.effect {
            Effect::Squeeze(compressor) => compressor.reset(),
            Effect::Drive(processor) => processor.reset(),
            Effect::Tone(equalizer) => equalizer.reset(),
            Effect::Echo(delay) => delay.reset(),
        }
    }

    /// The sound through the pedal, in place: at most as many frames as it was made for.
    ///
    /// Switched off it lets every sample through unchanged, and hears nothing.
    pub fn pass(&mut self, left: &mut [f32], right: &mut [f32]) {
        let wanted = self.settings[0];
        if self.open == wanted {
            if wanted > 0.0 {
                self.work(left, right);
            }
            return;
        }
        // While it is switched, the sound goes into the effect as far as the switch is open, and around it as far as not.
        let frames = left.len();
        let from = self.open;
        let step = if wanted > from { self.step } else { -self.step };
        let open = |n: usize| (from + step * (n + 1) as f32).clamp(0.0, 1.0);
        for (side, dry) in [&mut *left, &mut *right].into_iter().zip(&mut self.dry) {
            dry[..frames].copy_from_slice(side);
            for (n, sample) in side.iter_mut().enumerate() {
                *sample *= open(n);
            }
        }
        self.work(left, right);
        for (side, dry) in [&mut *left, &mut *right].into_iter().zip(&self.dry) {
            for (n, (sample, dry)) in side.iter_mut().zip(dry).enumerate() {
                *sample = dry * (1.0 - open(n)) + *sample * open(n);
            }
        }
        self.open = open(frames.saturating_sub(1));
        if self.open == 0.0 {
            self.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_knob_begins_in_its_range_and_nonsense_is_brought_there() {
        for kind in Kind::ALL {
            for (n, value) in kind
                .home()
                .into_iter()
                .enumerate()
                .take(1 + kind.knobs().len())
            {
                assert_eq!(kind.in_range(n, value), value, "{kind:?} {n}");
            }
        }
        assert_eq!(Kind::Echo.in_range(1, 9_999.0), 800.0);
        assert_eq!(Kind::Echo.in_range(1, f32::NAN), 450.0);
        assert_eq!(Kind::Drive.in_range(0, 7.0), 1.0);
    }

    #[test]
    fn switched_off_it_changes_nothing_and_forgets() {
        let sound: Vec<f32> = (0..512).map(|n| ((n * 37) % 101) as f32 / 300.0).collect();
        for kind in Kind::ALL {
            let mut pedal = Pedal::new(kind, &kind.home(), 48_000, 512);
            let (mut left, mut right) = (sound.clone(), sound.clone());
            pedal.pass(&mut left, &mut right);
            assert!(left != sound, "{kind:?} does something");
            let mut off = kind.home();
            off[0] = 0.0;
            pedal.set(&off);
            for _ in 0..2 {
                (left, right) = (sound.clone(), sound.clone());
                pedal.pass(&mut left, &mut right);
            }
            assert!(left == sound && right == sound, "{kind:?}");
            // Switched on again over silence, nothing of before is heard.
            pedal.set(&kind.home());
            for _ in 0..200 {
                (left, right) = (vec![0.0; 512], vec![0.0; 512]);
                pedal.pass(&mut left, &mut right);
                assert!(left.iter().all(|x| *x == 0.0), "{kind:?}");
            }
        }
    }
}
