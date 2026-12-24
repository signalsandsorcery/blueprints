//! The headless checks. Each compares what the app makes with what it must be, worked out by the simplest means.

use std::f64::consts::TAU;

use blueprint_testkit::{
    Outcome, Report, check_identical, check_noticed, check_null, fingerprint, first_sound,
};
use cantrips::gain::db_to_gain;
use scriptorium_codec::{SampleFormat, encode_wav};

use crate::demo;
use crate::master::{Chain, Held, Measure, NEAR, master, measure, together};
use crate::sound::{Sound, Writer};
use crate::target::{BUILT_IN, Target, parse};

/// As the command line has it.
const LIMIT: f32 = 6.0;

/// Run every scenario and give the report.
pub fn run() -> Report {
    let mut report = Report::new();
    if let Err(why) = all(&mut report) {
        report.check("the self-test ran to its end", Err(why));
    }
    report
}

fn all(report: &mut Report) -> Result<(), String> {
    meters(report)?;
    gain_alone(report)?;
    songs(report)?;
    the_knock(report)?;
    held_back(report)?;
    album(report)?;
    left_alone(report)?;
    other_files(report)?;
    refused(report);
    damaged(report)?;
    too_loud(report)?;
    Ok(())
}

fn sine(rate: u32, seconds: f64, hz: f64, level_db: f64, channels: usize) -> Sound {
    let level = 10f64.powf(level_db / 20.0);
    let one: Vec<f32> = (0..(seconds * f64::from(rate)) as usize)
        .map(|n| (level * (TAU * hz * n as f64 / f64::from(rate)).sin()) as f32)
        .collect();
    Sound {
        rate,
        channels: vec![one; channels],
    }
}

/// A song through a chain, in memory.
fn through(sound: &Sound, chain: Chain) -> Result<(Sound, Measure), String> {
    let mut channels = vec![Vec::new(); sound.channels.len()];
    let measure = crate::master::run(sound, chain, |block| {
        for (all, new) in channels.iter_mut().zip(block) {
            all.extend_from_slice(new);
        }
        Ok(())
    })?;
    let rate = sound.rate;
    Ok((Sound { rate, channels }, measure))
}

/// The song as a file of 24 bits, as the command line writes it.
fn as_file(sound: &Sound) -> Result<Vec<u8>, String> {
    let mut file = Writer::new(sound, SampleFormat::I24)?;
    for from in (0..sound.frames()).step_by(777) {
        let until = (from + 777).min(sound.frames());
        let block: Vec<&[f32]> = sound.channels.iter().map(|c| &c[from..until]).collect();
        file.add(&block)?;
    }
    Ok(file.finish())
}

fn near(what: &str, actual: f32, expected: f32, by: f32) -> Outcome {
    let text = format!("{actual:.2} {what}, {expected:.2} expected");
    if (actual - expected).abs() <= by {
        Ok(text)
    } else {
        Err(text)
    }
}

fn demo_songs() -> Result<Vec<(&'static str, Sound)>, String> {
    demo::songs()
        .into_iter()
        .map(|(name, bytes)| Ok((name, Sound::read(&bytes)?)))
        .collect()
}

/// EBU Tech 3341 gives a tone whose loudness is known: 1 kHz in stereo at −23 dBFS is −23 LUFS.
fn meters(report: &mut Report) -> Result<(), String> {
    let tone = measure(&sine(48_000, 20.0, 1_000.0, -23.0, 2))?;
    report.check(
        "a tone of 1 kHz at -23 dBFS",
        near("LUFS", tone.loudness, -23.0, 0.1),
    );
    report.check("its true peak", near("dBTP", tone.peak, -23.0, 0.1));
    // The samples of this one are all 3 dB below the top of the wave.
    let between = Sound {
        rate: 48_000,
        channels: vec![
            (0..48_000)
                .map(|n| if n / 2 % 2 == 0 { 0.5 } else { -0.5 })
                .collect(),
        ],
    };
    let peak = measure(&between)?.peak;
    report.check(
        "a peak between two samples is seen",
        near("dBTP", peak, -3.01, 0.4),
    );
    Ok(())
}

/// Where nothing has to be limited, mastering is a gain and nothing else.
fn gain_alone(report: &mut Report) -> Result<(), String> {
    let (_, song) = demo_songs()?.swap_remove(0);
    let target = Target {
        loudness: -30.0,
        peak: -1.0,
    };
    let done = master(&song, measure(&song)?, target, LIMIT)?;
    let (after, measured) = through(&song, done.chain)?;
    report.check(
        "a soft song made louder",
        near("LUFS", measured.loudness, -30.0, NEAR),
    );
    let gain = db_to_gain(done.chain.gain);
    let louder: Vec<f32> = song.channels[1].iter().map(|x| x * gain).collect();
    report.check(
        "it is the song times the gain, frame for frame",
        check_identical(&after.channels[1], &louder),
    );
    Ok(())
}

/// Every demo song to every built-in target, written as a file, read again and measured.
fn songs(report: &mut Report) -> Result<(), String> {
    for (name, song) in demo_songs()? {
        let before = measure(&song)?;
        report.note(
            name,
            format!(
                "{:.1} LUFS, range {:.1} LU, {:.1} dBTP, fingerprint {:016x}",
                before.loudness,
                before.range,
                before.peak,
                fingerprint(&song.channels[0])
            ),
        );
        for (word, target) in parse(BUILT_IN)? {
            let done = master(&song, before, target, LIMIT)?;
            let (after, _) = through(&song, done.chain)?;
            let file = measure(&Sound::read(&as_file(&after)?)?)?;
            let text = format!(
                "{:.2} LUFS, {:.2} dBTP, gain {:.1} dB, limited by {:.1} dB, {} rounds{}",
                file.loudness,
                file.peak,
                done.chain.gain,
                done.after.limited,
                done.rounds,
                if done.held == Held::No {
                    ""
                } else {
                    ", held back"
                }
            );
            let missing = target.loudness - file.loudness;
            let right = if done.held == Held::No {
                missing.abs() <= NEAR + 0.01
            } else {
                missing > 0.0
            };
            let good = right
                && file.peak <= target.peak + 0.001
                && done.after.limited <= LIMIT + 0.01
                && after.frames() == song.frames();
            report.check(
                format!("{name} to {word}"),
                if good { Ok(text) } else { Err(text) },
            );
        }
    }
    Ok(())
}

/// The limiter turns down the knock and leaves the music alone.
fn the_knock(report: &mut Report) -> Result<(), String> {
    let (_, song) = demo_songs()?.swap_remove(1);
    let target = Target {
        loudness: -16.0,
        peak: -1.0,
    };
    let done = master(&song, measure(&song)?, target, LIMIT)?;
    let (after, _) = through(&song, done.chain)?;
    let gain = db_to_gain(done.chain.gain);
    let louder: Vec<f32> = song.channels[0].iter().map(|x| x * gain).collect();
    let part = |from: f64, to: f64| (from * 48e3) as usize..(to * 48e3) as usize;
    let before_it = part(0.0, 6.09);
    report.check(
        "up to the knock the song is only louder",
        check_identical(&after.channels[0][before_it.clone()], &louder[before_it]),
    );
    let later = part(8.0, 14.0);
    report.check(
        "and from two seconds after it again",
        check_null(&after.channels[0][later.clone()], &louder[later], -60.0),
    );
    report.check(
        "the knock was turned down",
        if done.after.limited > 1.0 {
            Ok(format!("{:.1} dB", done.after.limited))
        } else {
            Err(format!("{:.1} dB", done.after.limited))
        },
    );
    Ok(())
}

/// A limit on the limiter is kept, and the song says that it is softer than asked.
fn held_back(report: &mut Report) -> Result<(), String> {
    let (_, song) = demo_songs()?.swap_remove(1);
    let target = Target {
        loudness: -9.0,
        peak: -1.0,
    };
    let done = master(&song, measure(&song)?, target, 1.0)?;
    let text = format!(
        "{:.1} LUFS for -9 asked, limited by {:.2} dB",
        done.after.loudness, done.after.limited
    );
    let good = done.held == Held::ByLimiter
        && done.after.limited <= 1.01
        && done.after.loudness < -9.0
        && done.after.peak <= -1.0;
    report.check(
        "with 1 dB of limiting the song stays softer",
        if good { Ok(text) } else { Err(text) },
    );
    Ok(())
}

/// Songs of an album stay as far apart as they were.
fn album(report: &mut Report) -> Result<(), String> {
    let mut songs = demo_songs()?;
    let measured: Vec<_> = songs
        .iter()
        .map(|(_, song)| Ok((measure(song)?, song.peak())))
        .collect::<Result<_, String>>()?;
    let target = Target {
        loudness: -16.0,
        peak: -1.0,
    };
    let targets = together(&measured, target, LIMIT);
    let mut after = Vec::new();
    for ((_, song), ((before, _), target)) in songs.drain(..).zip(measured.iter().zip(targets)) {
        after.push(master(&song, *before, target, LIMIT)?.after.loudness);
    }
    for (n, what) in [(0, "first"), (1, "second")] {
        let was = measured[2].0.loudness - measured[n].0.loudness;
        report.check(
            format!("album: from the {what} song to the loudest"),
            near("LU", after[2] - after[n], was, 0.1),
        );
    }
    report.check(
        "album: the loudest song is at the target",
        near("LUFS", after[2], -16.0, NEAR),
    );
    Ok(())
}

/// A song that has no loudness comes out as it went in, and a chain that has nothing to do changes nothing.
fn left_alone(report: &mut Report) -> Result<(), String> {
    let target = Target {
        loudness: -14.0,
        peak: -1.0,
    };
    let silence = Sound {
        rate: 48_000,
        channels: vec![vec![0.0; 100_000]],
    };
    for (what, sound) in [
        ("silence", silence),
        ("a third of a second", sine(44_100, 0.33, 440.0, -20.0, 1)),
    ] {
        let done = master(&sound, measure(&sound)?, target, LIMIT)?;
        let (after, _) = through(&sound, done.chain)?;
        let same = check_identical(&after.channels[0], &sound.channels[0]);
        let told = done.held == Held::TooShortOrQuiet;
        report.check(
            format!("{what} is left as it is, and said so"),
            same.and_then(|text| told.then_some(text).ok_or("not said".into())),
        );
    }
    let (_, song) = demo_songs()?.swap_remove(0);
    let idle = Chain {
        gain: 0.0,
        ceiling: Some(-1.0),
    };
    let (after, _) = through(&song, idle)?;
    report.check(
        "a limiter with nothing to limit gives the song, on its frame",
        check_identical(&after.channels[0], &song.channels[0]),
    );
    // One loud frame in silence comes out where it went in, though the limiter sees it 5 ms before.
    let mut click = vec![0.0; 48_000];
    click[20_000] = 1.0;
    let sound = Sound {
        rate: 48_000,
        channels: vec![click],
    };
    let (after, _) = through(&sound, idle)?;
    let at = first_sound(&after.channels[0]);
    let text = format!("{at:?}");
    report.check(
        "a click that is limited stays on its frame",
        if at == Some(20_000) {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// Mono, and other sample rates.
fn other_files(report: &mut Report) -> Result<(), String> {
    for (rate, channels) in [(44_100, 1), (96_000, 2), (22_050, 2)] {
        let mut sound = sine(rate, 8.0, 330.0, -24.0, channels);
        // A louder second in the middle, so that there is something to limit.
        let loud = 3 * rate as usize..4 * rate as usize;
        for channel in &mut sound.channels {
            channel[loud.clone()].iter_mut().for_each(|x| *x *= 8.0);
        }
        let target = Target {
            loudness: -12.0,
            peak: -2.0,
        };
        let done = master(&sound, measure(&sound)?, target, 24.0)?;
        let text = format!(
            "{:.2} LUFS, {:.2} dBTP",
            done.after.loudness, done.after.peak
        );
        let good = (done.after.loudness + 12.0).abs() <= NEAR && done.after.peak <= -2.0;
        report.check(
            format!("{channels} channels at {rate} Hz"),
            if good { Ok(text) } else { Err(text) },
        );
    }
    Ok(())
}

/// What cannot be mastered is refused with a reason.
fn refused(report: &mut Report) {
    let six = encode_wav(&vec![[0.1f32; 100]; 6], 48_000, SampleFormat::I16).unwrap_or_default();
    let empty = encode_wav(&[[0.0f32; 0]], 48_000, SampleFormat::I16).unwrap_or_default();
    for (what, bytes, why) in [
        ("six channels", six, "6 channels; mono or stereo only"),
        ("an empty file", empty, "no sound in it"),
        ("something else", b"not a song at all".to_vec(), ""),
    ] {
        report.check(
            format!("{what}: refused"),
            match Sound::read(&bytes) {
                Err(said) if said.contains(why) => Ok(said),
                Err(said) => Err(said),
                Ok(_) => Err("read as a song".into()),
            },
        );
    }
}

/// Files that are cut short or have a wrong byte where the header is: each is read as a sound or refused, and what is read
/// can be measured and mastered.
fn damaged(report: &mut Report) -> Result<(), String> {
    let sound = sine(8_000, 0.6, 330.0, -12.0, 2);
    let whole = as_file(&sound)?;
    let mut files: Vec<Vec<u8>> = (0..=80).map(|end| whole[..end].to_vec()).collect();
    // In the middle of a sample.
    files.push(whole[..whole.len() - 4].to_vec());
    for at in 0..80 {
        for byte in [0x00, 0x01, 0x7f, 0x80, 0xff] {
            let mut file = whole.clone();
            file[at] = byte;
            files.push(file);
        }
    }
    let (mut read, mut refused) = (0, 0);
    let mut wrong = Vec::new();
    for (n, file) in files.iter().enumerate() {
        let Ok(sound) = Sound::read(file) else {
            refused += 1;
            continue;
        };
        read += 1;
        // Every frame it names has to have been in the file.
        if sound.frames() * sound.channels.len() > file.len() {
            wrong.push(format!("file {n}: {} frames", sound.frames()));
            continue;
        }
        let target = Target {
            loudness: -16.0,
            peak: -1.0,
        };
        if let Ok(before) = measure(&sound)
            && let Ok(done) = master(&sound, before, target, LIMIT)
        {
            let (after, _) = through(&sound, done.chain)?;
            if after.channels.iter().flatten().any(|x| !x.is_finite()) {
                wrong.push(format!("file {n}: a sample that is no number"));
            }
        }
    }
    report.check(
        "damaged files are read as far as they go, or refused",
        if wrong.is_empty() && read > 0 && refused > 0 {
            Ok(format!("{read} read, {refused} refused"))
        } else {
            Err(format!("{read} read, {refused} refused, wrong: {wrong:?}"))
        },
    );
    Ok(())
}

/// The deliberate break: a limiter set half a decibel too high, held to the same peak.
fn too_loud(report: &mut Report) -> Result<(), String> {
    let (_, song) = demo_songs()?.swap_remove(1);
    let target = Target {
        loudness: -14.0,
        peak: -1.0,
    };
    let chain = master(&song, measure(&song)?, target, LIMIT)?.chain;
    for (what, by) in [("as it is", 0.0), ("half a decibel too high", 0.5)] {
        let chain = Chain {
            ceiling: chain.ceiling.map(|ceiling| ceiling + by),
            ..chain
        };
        let (after, _) = through(&song, chain)?;
        let peak = measure(&Sound::read(&as_file(&after)?)?)?.peak;
        let text = format!("{peak:.2} dBTP, {:.2} allowed", target.peak);
        let held = if peak <= target.peak + 0.001 {
            Ok(text)
        } else {
            Err(text)
        };
        report.check(
            format!("a limiter {what}"),
            if by == 0.0 { held } else { check_noticed(held) },
        );
    }
    Ok(())
}
