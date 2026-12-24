//! The self-test: the example song, copies of it with damage, and the inspector's own arithmetic.
//!
//! 1. **The example** is whole, and every figure the inspector gives for it is the one written here.
//! 2. **Damage is found.** One bit of the file is changed, at 240 places from its first byte to its last, and the file
//!    is cut at 24 lengths. A copy with damage must never be shown as a song with other figures. A sound made by hand,
//!    with samples that no 16 bits hold and every hash right, is refused.
//! 3. **Levels, waves and JSON** are checked against sounds and names that are made here.
//!
//! That the reader finds every kind of damage the format knows is proven where the reader is, with Runepact's
//! conformance kit. `tests/kit.rs` runs the inspector over the same kit.

use std::collections::BTreeMap;

use blueprint_testkit::{Report, check_same};

use crate::{Code, Level, Refusal, json, level, open, outline, plays_for, transitions};

/// The song that the page shows as its example: two scenes of 8 s, made from generated tones.
pub const EXAMPLE: &[u8] = include_bytes!("../web/page/example.sasplay");
/// Its JSON text as a number (64-bit FNV-1a over the bytes): scenes, transitions, lengths and levels, all of them.
const EXAMPLE_JSON: u64 = 0x5574_7c2b_1859_cb27;
/// How long it plays by itself, in frames: 16.24 s.
const EXAMPLE_PLAYS_FOR: usize = 779_520;
/// How many bits are changed, one at a time, and at how many lengths the file is cut.
const BITS: usize = 240;
const CUTS: usize = 24;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 6] = [
        ("the example", the_example),
        ("damage", damage),
        ("samples out of range", out_of_range),
        ("levels", levels),
        ("waves", waves),
        ("JSON", written),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(error));
        }
    }
    report
}

fn fingerprint(text: &str) -> u64 {
    let step = |hash: u64, byte: &u8| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
    text.bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| step(hash, &byte))
}

fn the_example(report: &mut Report) -> Result<(), String> {
    let song = open(EXAMPLE).map_err(|refusal| format!("the example is refused: {refusal}"))?;
    let names: Vec<&str> = song
        .scenes
        .iter()
        .map(|scene| scene.name.as_str())
        .collect();
    report.check(
        "the example: its scenes",
        check_same("scenes", &names, &["Loop A", "Loop B"]),
    );

    // Every pair of two scenes and silence but silence to silence and a scene to itself.
    let all = transitions(&song);
    let ends = |heard: bool| {
        let chosen = all
            .iter()
            .filter(move |transition| transition.heard || !heard);
        chosen
            .map(|transition| (transition.from, transition.to))
            .collect::<Vec<_>>()
    };
    let (a, b) = (Some(0), Some(1));
    let every = [(None, a), (None, b), (a, b), (a, None), (b, a), (b, None)];
    report.check(
        "the example: its transitions",
        check_same("transitions", &ends(false), &every),
    );
    let route = [(None, a), (a, b), (b, None)];
    report.check(
        "the example: what is heard",
        check_same("of them heard", &ends(true), &route),
    );

    // The length once more, from the transitions alone: each one, and the scene up to where the next begins.
    let heard: Vec<_> = all.iter().filter(|transition| transition.heard).collect();
    let joins: usize = heard
        .iter()
        .map(|transition| transition.join.clip.frames())
        .sum();
    let scenes = heard
        .windows(2)
        .map(|pair| pair[1].join.leave_at - pair[0].join.enter_at);
    let by_hand = joins + scenes.sum::<usize>() + song.final_silence_frames;
    let found = plays_for(&song);
    report.check(
        "the example: its length",
        match found == by_hand && found == EXAMPLE_PLAYS_FOR {
            true => Ok(format!(
                "{found} frames, and the same added up from its transitions"
            )),
            false => Err(format!(
                "{found} frames; by hand {by_hand}; expected {EXAMPLE_PLAYS_FOR}"
            )),
        },
    );

    let text = json::song(&song);
    let found = fingerprint(&text);
    report.check(
        "the example: every figure",
        match found == EXAMPLE_JSON {
            true => Ok(format!("{found:016x} over {} letters of JSON", text.len())),
            false => Err(format!(
                "{found:016x}, expected {EXAMPLE_JSON:016x}: {text}"
            )),
        },
    );
    Ok(())
}

/// What a damaged copy may be: refused, or, where the changed bit says nothing, the very same song.
fn judge(
    copy: &[u8],
    whole: &str,
    codes: &mut BTreeMap<&'static str, usize>,
) -> Result<bool, String> {
    match open(copy) {
        Err(refusal) => {
            let code = refusal.code.map_or("no code", Code::as_str);
            *codes.entry(code).or_default() += 1;
            Ok(true)
        }
        Ok(song) if json::song(&song) == whole => Ok(false),
        Ok(song) => Err(format!("shown as another song: {}", json::song(&song))),
    }
}

fn damage(report: &mut Report) -> Result<(), String> {
    let whole = json::answer(&open(EXAMPLE));
    let (mut codes, mut same) = (BTreeMap::new(), 0);
    for number in 0..BITS {
        let at = number * (EXAMPLE.len() - 1) / (BITS - 1);
        let mut copy = EXAMPLE.to_vec();
        copy[at] ^= 1 << (number % 8);
        let refused = judge(&copy, &whole, &mut codes)
            .map_err(|e| format!("bit {number} of byte {at}: {e}"))?;
        same += usize::from(!refused);
    }
    let found: Vec<String> = codes
        .iter()
        .map(|(code, count)| format!("{count} {code}"))
        .collect();
    report.check(
        "damage: one changed bit",
        match same {
            0 => Ok(format!("{BITS} copies, all refused: {}", found.join(", "))),
            _ => Err(format!(
                "{same} of {BITS} copies with a changed bit are shown as the whole song"
            )),
        },
    );

    let mut codes = BTreeMap::new();
    for number in 0..CUTS {
        let length = number * EXAMPLE.len() / CUTS;
        let refused = judge(&EXAMPLE[..length], &whole, &mut codes)
            .map_err(|e| format!("cut at {length}: {e}"))?;
        if !refused {
            return Err(format!(
                "the first {length} bytes are shown as the whole song"
            ));
        }
    }
    let found: Vec<String> = codes
        .iter()
        .map(|(code, count)| format!("{count} {code}"))
        .collect();
    report.check(
        "damage: a file that ends early",
        Ok(format!("{CUTS} lengths, all refused: {}", found.join(", "))),
    );
    Ok(())
}

/// The example with another sound in the place of one of its transitions, and every hash and checksum right. It is one
/// FLAC frame made by hand: on the left each sample is twice the one before it, so the 16th is beyond 16 bits.
fn too_loud() -> Vec<u8> {
    // Where the frame of `audio/a-to-b.flac` begins. The new one is as long.
    const AT: usize = 138_747;
    let frame = [
        &[0xFF, 0xF8, 0x7A, 0x18, 0x00, 0x01, 0xDF, 0xA6][..],
        &[0x40, 0x00, 0x01, 0xE0, 0x00, 0x02, 0x00, 0x6A],
        &[0xAA; 118],
        &[0xA8],
        &[0; 52],
        &[0x02, 0x00, 0x00, 0x00, 0x67, 0xE0],
    ]
    .concat();
    let mut copy = EXAMPLE.to_vec();
    copy[AT..AT + frame.len()].copy_from_slice(&frame);
    // Its SHA-256 in the manifest, and the archive's CRC-32 of the sound and of the manifest, wherever they stand.
    let hashes: [(&[u8], &[u8]); 3] = [
        (
            b"e3af980be9d6e980eb8445805a8f5748db6a44d498985806d33b66ba7c4d2831",
            b"dffdeda7bdecb6a993e087bb80ceca0ce07c091ca9c9a22d660862c2b66746cb",
        ),
        (&[0x9D, 0x06, 0x7E, 0x1D], &[0x9C, 0x7B, 0xBF, 0x7F]),
        (&[0x45, 0xAF, 0x32, 0x2F], &[0xD5, 0xAC, 0x7F, 0xBB]),
    ];
    for (old, new) in hashes {
        for at in 0..=copy.len() - old.len() {
            if copy[at..].starts_with(old) {
                copy[at..at + new.len()].copy_from_slice(new);
            }
        }
    }
    copy
}

fn out_of_range(report: &mut Report) -> Result<(), String> {
    let opened = open(&too_loud());
    let shown = json::answer(&opened);
    let refused = opened.is_err_and(|refusal| {
        refusal.code == Some(Code::FlacDecodeMismatch)
            && refusal.message.starts_with("a-to-b: FLAC_SAMPLE_RANGE")
    });
    report.check(
        "damage: samples out of range, every hash right",
        match refused && shown.starts_with("{\"sound\":false,") {
            true => Ok(format!(
                "refused, and nothing of the song is shown: {shown}"
            )),
            false => Err(shown.chars().take(200).collect()),
        },
    );
    Ok(())
}

fn levels(report: &mut Report) -> Result<(), String> {
    let same = |what: &str, found: Level, peak: f64, rms: f64| {
        let near = (found.peak - peak).abs() < 1e-12 && (found.rms - rms).abs() < 1e-12;
        match near {
            true => Ok(format!(
                "{what}: loudest {}, average {}",
                found.peak, found.rms
            )),
            false => Err(format!("{what}: {found:?}, expected {peak} and {rms}")),
        }
    };
    // The lowest number a sample can be is full level. No sample is higher than one step below it.
    let square: Vec<i16> = (0..960)
        .map(|n| if n % 4 < 2 { i16::MIN } else { i16::MAX })
        .collect();
    let rms = ((32_768f64.powi(2) + 32_767f64.powi(2)) / 2.0).sqrt() / 32_768.0;
    report.check(
        "levels: a square wave at full level",
        same("square", level(&square), 1.0, rms),
    );
    // Half level on the left and nothing on the right: the average is over both.
    let left: Vec<i16> = (0..960)
        .map(|n| if n % 2 == 0 { 16_384 } else { 0 })
        .collect();
    report.check(
        "levels: one channel at half level",
        same("left alone", level(&left), 0.5, 0.125f64.sqrt()),
    );
    report.check(
        "levels: silence",
        same("silence", level(&[0; 64]), 0.0, 0.0),
    );
    report.check(
        "levels: a sound of no length",
        same("nothing", level(&[]), 0.0, 0.0),
    );
    Ok(())
}

fn waves(report: &mut Report) -> Result<(), String> {
    // Six frames that rise on the left and fall on the right, in three parts.
    let ramp = [0, 0, 100, -100, 200, -200, 300, -300, 400, -400, 500, -500];
    let found: Vec<i32> = outline(&ramp, 3)
        .iter()
        .map(|x| (x * 32_768.0) as i32)
        .collect();
    report.check(
        "waves: lows and highs of both channels",
        check_same("numbers", &found, &[-100, 100, -300, 300, -500, 500]),
    );
    // More parts than frames: the parts that hold no frame are flat.
    let found: Vec<i32> = outline(&ramp[..4], 4)
        .iter()
        .map(|x| (x * 32_768.0) as i32)
        .collect();
    report.check(
        "waves: more parts than frames",
        check_same("numbers", &found, &[0, 0, 0, 0, 0, 0, -100, 100]),
    );
    report.check(
        "waves: no parts",
        check_same("numbers", &outline(&ramp, 0), &[]),
    );

    // Two minutes, silent but for the last frame: frames × parts is more than 32 bits hold, as a browser counts.
    let mut long = vec![0i16; 2 * 6_000_000];
    long[2 * 5_999_999] = 1_000;
    let wave = outline(&long, 1_000);
    let sound: Vec<usize> = (0..wave.len()).filter(|n| wave[*n] != 0.0).collect();
    report.check(
        "waves: the last part of a long sound",
        check_same("numbers that are not 0", &sound, &[1_999]),
    );

    // No part reaches past the loudest sample, and one part reaches it.
    let song = open(EXAMPLE).map_err(|refusal| refusal.to_string())?;
    let samples = song.scenes[0].clip.samples();
    let wave = outline(samples, 1_000);
    let highest = wave.iter().fold(0f32, |most, x| most.max(x.abs()));
    report.check(
        "waves: the example's first scene",
        match wave.len() == 2_000 && f64::from(highest) == level(samples).peak {
            true => Ok(format!("1000 parts, the highest at {highest}")),
            false => Err(format!("{} numbers, the highest at {highest}", wave.len())),
        },
    );
    Ok(())
}

fn written(report: &mut Report) -> Result<(), String> {
    // A song's names are its maker's: quotes, a line end, a tab and letters of any language.
    let name = "A \"loud\" one\\\n\tÜber 🎵\u{1}";
    let quoted = json::quote(name);
    let expected = "\"A \\\"loud\\\" one\\\\\\u000a\\u0009Über 🎵\\u0001\"";
    report.check(
        "JSON: a name with quotes and line ends",
        check_same("texts", &[quoted.as_str()], &[expected]),
    );

    let refusal = |code| Refusal {
        code,
        message: "clip-a: \"chunk\" 2".into(),
    };
    let found = [
        json::refusal(&refusal(Some(Code::ChunkHashMismatch))),
        json::refusal(&refusal(None)),
    ];
    let expected = [
        r#"{"sound":false,"code":"CHUNK_HASH_MISMATCH","message":"clip-a: \"chunk\" 2"}"#
            .to_string(),
        r#"{"sound":false,"code":null,"message":"clip-a: \"chunk\" 2"}"#.to_string(),
    ];
    report.check(
        "JSON: a refusal, with a code and without",
        check_same("texts", &found, &expected),
    );
    Ok(())
}
