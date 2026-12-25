//! One take from its beginning to its report, and what an earlier run left behind.

use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use aethergate::Granted;
use cantrips::gain::{MIN_DB, gain_to_db};
use scriptorium_record::{
    Doubt, Ended, FinishError, Found, GapCause, Origin, Report, Status, Step, Storage, TakeOptions,
    Writer, discard_empty, recover, recover_confirmed, start,
};

use crate::capture::{Deck, channels};

/// What a take from this device should be like: 24 bits, and at most a second at risk.
pub fn options(folder: &Path, name: &str, origin: Origin, granted: &Granted) -> TakeOptions {
    let wide = channels(granted) as u16;
    let mut options = TakeOptions::new(folder, name, origin, wide, granted.rate);
    options.max_block = granted.max_frames_per_call as usize;
    options
}

/// A take that is being recorded.
pub struct Take<S: Storage> {
    writer: Writer<S>,
}

impl<S: Storage> Take<S> {
    /// Makes the files, and hands the callback its end. Never on the audio thread: it waits for the disk.
    pub fn begin(disk: S, options: &TakeOptions, deck: &mut Deck) -> Result<Take<S>, String> {
        let (tap, writer) = start(disk, options).map_err(|e| e.to_string())?;
        deck.record(tap)?;
        Ok(Take { writer })
    }

    /// Writes what has come in. Call it some twenty times a second. Once the take is over it gives the report.
    pub fn work(&mut self) -> Option<Result<Report, FinishError>> {
        loop {
            match self.writer.poll() {
                Step::Idle => return None,
                Step::Busy | Step::Stopping(_) => {}
                Step::Finished(report) => return Some(Ok(report)),
                Step::Unfinished(error) => return Some(Err(error)),
            }
        }
    }

    /// How it is doing: above all, how much can no longer be lost.
    pub fn status(&self) -> Status {
        self.writer.monitor().status()
    }

    /// The device is gone, and the callback is not called any more.
    pub fn device_gone(&self) {
        self.writer.monitor().stop(Ended::DeviceLost);
    }
}

/// Finishes what an earlier run left behind, and says so, one line for each.
pub fn look_back<S: Storage>(disk: &S, folder: &Path, origin: Origin) -> io::Result<Vec<String>> {
    let found = recover(disk, folder, origin)?;
    Ok(found.iter().map(|found| settle(disk, found)).collect())
}

/// Finishes one take that [`look_back`] has left alone, because somebody might still record it.
pub fn finish<S: Storage>(disk: &S, part: &Path) -> String {
    settle(disk, &recover_confirmed(disk, part))
}

/// Says what was found. Then it has been said, and the next start need not say it again.
fn settle<S: Storage>(disk: &S, found: &Found) -> String {
    let line = tell(found);
    let done = match found {
        Found::Recovered(report) | Found::AlreadyFinished(report) | Found::Moved(report) => {
            report.acknowledge(disk)
        }
        Found::Empty(path) => discard_empty(disk, path),
        _ => Ok(()),
    };
    match done {
        Ok(()) => line,
        Err(error) => format!("{line} (its notes stay on the disk: {error})"),
    }
}

/// What was found, in words.
fn tell(found: &Found) -> String {
    match found {
        Found::Recovered(report) => format!("SAVED FROM AN EARLIER RUN: {}", say(report)),
        Found::AlreadyFinished(report) => format!("finished earlier: {}", say(report)),
        Found::Moved(report) => format!("finished earlier, and moved since: {}", say(report)),
        Found::InUse(path) => format!("{}: another recorder is writing it", path.display()),
        Found::NeedsConfirmation { path, why } => {
            let why = match why {
                Doubt::NetworkDrive => "it is on a network drive",
                Doubt::OtherOrigin => "another computer made it",
                Doubt::NoLocks => "this disk cannot say who writes",
            };
            let path = path.display();
            format!("{path}: left alone, because {why}. If nobody records it, use --finish with it")
        }
        Found::Empty(path) => format!("{}: empty, and removed", path.display()),
        Found::NotUnderstood { path, why } => format!("{}: left alone: {why}", path.display()),
        Found::Failed { path, error } => {
            format!("{}: not finished yet: {error}", path.display())
        }
        _ => "something this version does not know".into(),
    }
}

/// A finished take, in words.
pub fn say(report: &Report) -> String {
    let mut text = format!(
        "{}, {}",
        report.path.display(),
        clock(report.frames, report.sample_rate)
    );
    if let Some(peak) = report.peak {
        text += &format!(", highest level {}", level(peak));
        if peak > 1.0 {
            text += " (TOO LOUD: it is cut off there)";
        }
    }
    text += match report.ended {
        Ended::Normal => "",
        Ended::Interrupted => "; it was cut off",
        Ended::DeviceLost => "; the device went away",
        Ended::DiskFull => "; THE DISK IS FULL",
        Ended::WriteFailed => "; THE DISK FAILED",
        Ended::GapTooLong => "; nothing came in for too long",
        _ => "; it ended by itself",
    };
    for gap in &report.gaps {
        let why = match gap.cause {
            GapCause::Device => "the device lost them",
            GapCause::Overflow => "the disk was too slow",
            GapCause::Rejected => "they came in a wrong form",
        };
        let at = clock(gap.at, report.sample_rate);
        text += &format!("\n  {} frames are missing at {at}: {why}", gap.frames);
    }
    if !report.gaps_complete {
        text += "\n  there may be more places where frames are missing";
    }
    text
}

/// Minutes, seconds and tenths.
pub fn clock(frames: u64, rate: u32) -> String {
    let tenths = frames * 10 / u64::from(rate.max(1));
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A level in decibels.
pub fn level(peak: f32) -> String {
    match gain_to_db(peak) {
        MIN_DB => "silence".into(),
        db => format!("{db:.1} dB"),
    }
}

/// The number of this installation, made once and kept in `file`. With it a take can say who made it, and nobody finishes
/// one that another computer is still recording in a shared folder. So keep it out of folders that are shared.
pub fn origin(file: &Path) -> io::Result<Origin> {
    let words = [RandomState::new(), RandomState::new()].map(|state| state.build_hasher().finish());
    let mut number = [0; 16];
    number[..8].copy_from_slice(&words[0].to_le_bytes());
    number[8..].copy_from_slice(&words[1].to_le_bytes());
    match fs::File::create_new(file) {
        Ok(mut new) => {
            new.write_all(&number)?;
            new.sync_all()?;
            Ok(Origin(number))
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let kept = fs::read(file)?;
            let not_ours = |_| io::Error::other(format!("{}: not made by us", file.display()));
            Ok(Origin(kept.try_into().map_err(not_ours)?))
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_levels_are_said_in_words() {
        assert_eq!(clock(48_000 * 125 + 24_000, 48_000), "2:05.5");
        assert_eq!(clock(0, 0), "0:00.0");
        assert_eq!(level(0.5), "-6.0 dB");
        assert_eq!(level(0.0), "silence");
        assert_eq!(
            level(1e-6),
            "silence",
            "under what the kit counts as a level"
        );
    }

    #[test]
    fn an_installation_has_one_number_and_keeps_it() {
        let name = format!("unbreakable-recorder-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let first = origin(&file).unwrap();
        assert_eq!(origin(&file).unwrap(), first);
        fs::write(&file, "something else").unwrap();
        assert!(origin(&file).is_err());
        fs::remove_file(&file).unwrap();
        assert_ne!(origin(&file).unwrap(), first);
        fs::remove_file(&file).unwrap();
    }
}
