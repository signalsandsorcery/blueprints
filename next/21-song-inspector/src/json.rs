//! A song, or why it is refused, as one JSON text: for the page, and for any program that reads `--json`.
//!
//! A sound song:
//!
//! ```text
//! {"sound":true,"format":3,"id":"…","scenes":[{"id":"…","name":"…","bpm":120,"clip":0,"frames":384000,"peak":0.5,"rms":0.2}],
//!  "joins":[{"from":null,"to":0,"leaveAt":0,"enterAt":2400,"clip":2,"frames":2400,"peak":0.4,"rms":0.1}],
//!  "missing":[[1,0]],"order":[0,1],"stay":{"place":0,"from":96000,"to":288000},"finalSilence":12000}
//! ```
//!
//! `from` and `to` are places in `scenes`, or `null` for silence. `clip` is the sound's number, which
//! [`clip`](crate::clip) takes. `missing` is every way that has no transition, from and to. `bpm` and `stay` are `null` when the song has none. Lengths are in frames, 48,000 to a
//! second.
//!
//! A refused song: `{"sound":false,"code":"CHUNK_HASH_MISMATCH","message":"…"}`. The code is `null` for a damaged song
//! of version 2, which had no codes for damage.

use std::fmt::Write;

use crate::{Clip, Refusal, Song, level, missing, transitions};

/// The song as JSON, or the refusal.
pub fn answer(opened: &Result<Song, Refusal>) -> String {
    match opened {
        Ok(song) => self::song(song),
        Err(refusal) => self::refusal(refusal),
    }
}

/// A sound song as JSON.
pub fn song(song: &Song) -> String {
    let place = |edge: Option<usize>| edge.map_or("null".into(), |place| place.to_string());
    let list = |items: Vec<String>| format!("[{}]", items.join(","));

    let scenes = song.scenes.iter().enumerate().map(|(number, scene)| {
        // A tempo is always a number: it comes from the song's manifest, which is JSON and has no other.
        let bpm = scene.bpm.map_or("null".into(), |bpm| bpm.to_string());
        let (id, name) = (quote(&scene.id), quote(&scene.name));
        let sound = sound(number, &scene.clip);
        format!("{{\"id\":{id},\"name\":{name},\"bpm\":{bpm},{sound}}}")
    });
    let joins = transitions(song)
        .into_iter()
        .enumerate()
        .map(|(number, transition)| {
            let (from, to) = (place(transition.from), place(transition.to));
            let (leave, enter) = (transition.join.leave_at, transition.join.enter_at);
            let sound = sound(song.scenes.len() + number, &transition.join.clip);
            format!(
                "{{\"from\":{from},\"to\":{to},\"leaveAt\":{leave},\"enterAt\":{enter},{sound}}}"
            )
        });
    let missing = missing(song)
        .into_iter()
        .map(|(from, to)| format!("[{},{}]", place(from), place(to)));
    let order = song.order.iter().map(usize::to_string);
    let stay = song.stay.as_ref().map_or("null".into(), |stay| {
        let (place, frames) = (stay.place, &stay.frames);
        format!(
            "{{\"place\":{place},\"from\":{},\"to\":{}}}",
            frames.start, frames.end
        )
    });
    format!(
        "{{\"sound\":true,\"format\":{},\"id\":{},\"scenes\":{},\"joins\":{},\"missing\":{},\"order\":{},\"stay\":{stay},\
         \"finalSilence\":{}}}",
        song.format_version,
        quote(&song.id),
        list(scenes.collect()),
        list(joins.collect()),
        list(missing.collect()),
        list(order.collect()),
        song.final_silence_frames
    )
}

/// A refusal as JSON.
pub fn refusal(refusal: &Refusal) -> String {
    let code = refusal
        .code
        .map_or("null".into(), |code| quote(code.as_str()));
    let message = quote(&refusal.message);
    format!("{{\"sound\":false,\"code\":{code},\"message\":{message}}}")
}

/// What every sound has: its number, its length and its level.
fn sound(number: usize, clip: &Clip) -> String {
    let level = level(clip.samples());
    let (frames, peak, rms) = (clip.frames(), level.peak, level.rms);
    format!("\"clip\":{number},\"frames\":{frames},\"peak\":{peak},\"rms\":{rms}")
}

/// A text between quotes, as JSON writes it: a song's names are its maker's and may hold anything.
pub fn quote(text: &str) -> String {
    let mut out = String::from('"');
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // Line ends and the other signs below a space must not stand in a JSON text as they are.
            letter if u32::from(letter) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(letter));
            }
            letter => out.push(letter),
        }
    }
    out.push('"');
    out
}
