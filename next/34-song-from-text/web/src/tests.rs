//! The page's calls, in the order in which a page makes them, and what is heard then.

use std::ops::Range;

use minstrel_engine::song::{PlayableSong, open_song};
use song_from_text::band::RATE;
use song_from_text::selftest::NIGHT_DRIVE;

use super::*;

fn write(bytes: &[u8]) {
    assert!(!room(bytes.len()).is_null());
    desk(|d| d.file.copy_from_slice(bytes));
}

/// What the worker says about a text.
fn ask(words: &str, call: extern "C" fn() -> usize) -> String {
    write(words.as_bytes());
    let bytes = call();
    let text = desk(|d| d.text.clone());
    assert_eq!(text.len(), bytes);
    text
}

/// The page with the song of a text: its audio thread, and what it was told so far.
struct Page {
    song: PlayableSong,
    heard: [Vec<f32>; 2],
    /// Frame, what, scene, place, number.
    told: Vec<(u64, i32, i32, i32, u64)>,
}

impl Page {
    fn open(words: &str) -> Page {
        let answer = ask(words, compose);
        assert!(answer.starts_with("{\"song\":true,"), "{answer}");
        let file = desk(|d| d.song.clone());
        assert!(start(RATE) && !play() && !go(0));
        write(&file);
        assert!(load());
        Page {
            song: open_song(&file).unwrap(),
            heard: [Vec::new(), Vec::new()],
            told: Vec::new(),
        }
    }

    fn hear_to(&mut self, frame: usize) {
        while self.heard[0].len() < frame {
            render(MAX_FRAMES);
            for (channel, side) in self.heard.iter_mut().enumerate() {
                deck(|d| side.extend_from_slice(d.output(channel).unwrap()));
            }
            while next_light() {
                let of = |n: f64| n as u64;
                self.told
                    .push((of(light_frame()), what(), scene(), place(), of(number())));
                assert_eq!(light_step() == -1, what() == 2);
            }
            assert!(light_step() == -1 && light_frame().is_infinite() && what() == -1);
        }
    }

    /// How long a scene lasts, from the reader and not from the module.
    fn length(&self, scene: usize) -> usize {
        self.song.song().join(Some(scene), None).unwrap().leave_at
    }

    /// Whether a scene is heard from a frame on. `from` leaves out what may still ring from the one before it.
    fn is_scene(&self, scene: usize, at: usize, part: Range<usize>) -> bool {
        let samples = self.song.song().scenes[scene].clip.samples();
        let mut frames = part.map(|n| (samples[2 * n], samples[2 * n + 1], at + n));
        frames.all(|(left, right, n)| {
            let step = |sample: i16| f32::from(sample) / 32_768.0;
            self.heard[0][n] == step(left) && self.heard[1][n] == step(right)
        })
    }

    /// How long the transition into a scene is.
    fn ring(&self, from: usize, to: usize) -> usize {
        self.song
            .song()
            .join(Some(from), Some(to))
            .unwrap()
            .enter_at
    }
}

#[test]
fn the_worker_reads_a_text_and_makes_its_song() {
    let tune = text::read(NIGHT_DRIVE).unwrap();
    assert_eq!(ask(NIGHT_DRIVE, check), json::tune(&tune, None).unwrap());
    assert_eq!(song_bytes(), 0);
    let made = ask(NIGHT_DRIVE, compose);
    let file = desk(|d| d.song.clone());
    assert_eq!(file.len(), song_bytes());
    assert_eq!(
        file,
        song_from_text::compose(NIGHT_DRIVE, "song-from-text").unwrap()
    );
    let frames = open_song(&file).unwrap().frames();
    assert_eq!(made, json::tune(&tune, Some(frames)).unwrap());

    // What is wrong with a text, and then there is no song to save.
    for call in [check, compose] {
        let wrong = ask("tempo 100\ntrack a sax", call);
        let place = "{\"song\":false,\"line\":2,\"column\":9,\"letters\":3,\"what\":\"";
        assert!(wrong.starts_with(place), "{wrong}");
    }
    assert_eq!(song_bytes(), 0);
    let loud = "tempo 100\ntrack a saw 12\ntrack b saw 12\nscene A 2 bars\na c2+c3+c4\nb c2+c3+c4\norder A";
    assert!(ask(loud, check).starts_with("{\"song\":true,"));
    assert!(ask(loud, compose).starts_with("{\"song\":false,\"what\":\"the song is too loud by "));
    write(&[b'#', 0xff]);
    assert!(check() > 0 && desk(|d| d.text.contains("UTF-8")));
}

#[test]
fn a_song_plays_to_its_end_and_every_scene_is_told_on_its_frame() {
    let mut page = Page::open(NIGHT_DRIVE);
    assert!(play());
    let whole = page.song.frames() as usize;
    page.hear_to(whole + 4_800);

    let order = page.song.song().order.clone();
    let (mut at, mut wanted) = (0, Vec::new());
    for (place, &scene) in order.iter().enumerate() {
        let length = page.length(scene);
        wanted.push((at as u64, 0, scene as i32, place as i32, length as u64));
        let ring = place
            .checked_sub(1)
            .map_or(0, |before| page.ring(order[before], scene));
        assert!(page.is_scene(scene, at, ring..length), "place {place}");
        at += length;
    }
    let (rest, begun) = page.told.split_last().unwrap();
    assert_eq!(begun, wanted);
    assert!(rest.1 == 2 && (whole..whole + MAX_FRAMES).contains(&(rest.0 as usize)));
    assert!(
        page.heard
            .iter()
            .all(|side| side[whole..].iter().all(|s| *s == 0.0))
    );

    // And once more.
    page.told.clear();
    let again = page.heard[0].len();
    assert!(play());
    page.hear_to(again + 4_800);
    assert_eq!(page.told[0].0, again as u64);
    assert!(page.is_scene(order[0], again, 0..4_800));
}

#[test]
fn a_scene_that_is_pressed_comes_when_the_one_that_plays_is_over() {
    let mut page = Page::open(NIGHT_DRIVE);
    let last = page.song.song().scenes.len() - 1;
    // Nothing plays: the song begins with the scene.
    assert!(go(1) && !go(last + 1));
    page.hear_to(4_800);
    let length = page.length(1);
    assert_eq!(page.told, [(0, 0, 1, 1, length as u64)]);

    // Another one waits, is taken back by the scene that plays, and is asked for again.
    page.told.clear();
    let at = length as u64;
    for (scene, told) in [(last, last as i32), (1, -1), (last, last as i32)] {
        assert!(go(scene));
        page.hear_to(page.heard[0].len() + 1);
        let (_, what, scene, place, number) = page.told.pop().unwrap();
        assert_eq!((what, scene, place, number), (1, told, -1, at));
    }
    page.hear_to(length + page.length(last));
    assert_eq!(page.told[0].0, at);
    assert_eq!((page.told[0].1, page.told[0].2), (0, last as i32));
    assert!(page.is_scene(1, 0, 0..length));
    assert!(page.is_scene(last, length, page.ring(1, last)..page.length(last)));

    // It was the last one. While it still rings, a scene begins at once.
    page.told.clear();
    page.hear_to(page.heard[0].len() + 256);
    let now = page.heard[0].len();
    assert!(go(0));
    page.hear_to(now + 4_800);
    let (begins, what, scene, place, _) = page.told[0];
    assert_eq!((what, scene, place), (0, 0, 0));
    assert!((now..now + 384).contains(&(begins as usize)), "{begins}");
    assert!(page.is_scene(0, begins as usize, 0..4_000));
}

#[test]
fn a_wish_on_any_block_before_a_scene_is_over_is_never_lost() {
    let words = "tempo 240\ntrack a soft\nscene A 1 bar\na c4 . . .\nscene B 1 bar\na e4 . . .\n\
                 scene C 1 bar\na g4 . . .\norder A B A B C";
    let end = Page::open(words).length(0);
    for blocks in 0..6 {
        let mut page = Page::open(words);
        assert!(play());
        let pressed = (end / MAX_FRAMES + 3 - blocks) * MAX_FRAMES;
        page.hear_to(pressed);
        assert!(go(2));
        page.hear_to(3 * end + 256);
        let begun: Vec<_> = page.told.iter().filter(|told| told.1 == 0).collect();
        let c = begun.iter().position(|told| told.2 == 2);
        let c = c.unwrap_or_else(|| panic!("pressed on frame {pressed} of {end}: {:?}", page.told));
        assert_eq!(begun[c].0 as usize, end * if pressed < end { 1 } else { 2 });
        assert_eq!(begun[c].3, 4);
        assert_eq!(begun.len(), c + 1, "C is the last one");
    }
}

#[test]
fn a_scene_pressed_on_the_last_frame_of_the_song_s_last_scene_begins() {
    let mut page = Page::open("tempo 240\ntrack a soft\nscene A 1 bar\na c4 . . .\norder A");
    let end = page.length(0);
    assert!(end.is_multiple_of(MAX_FRAMES) && play());
    page.hear_to(end);
    page.told.clear();
    assert!(go(0));
    page.hear_to(end + 4_800);
    assert_eq!(page.told.len(), 1);
    assert_eq!(page.told[0].0, end as u64 + 256);
    assert!(page.is_scene(0, end + 256, 0..4_000));
}

#[test]
fn stop_fades_out_and_what_is_pressed_then_begins_after_it() {
    let mut page = Page::open(NIGHT_DRIVE);
    let file = desk(|d| d.song.clone());
    assert!(play());
    page.hear_to(48_000);
    write(&file);
    assert!(!load(), "it plays");
    page.told.clear();
    stop();
    page.hear_to(49_000);
    let at = |page: &Page, n: usize| page.heard[0][n].abs();
    let steps = (47_900..48_300).map(|n| (page.heard[0][n + 1] - page.heard[0][n]).abs());
    let before = (47_000..47_900).map(|n| (page.heard[0][n + 1] - page.heard[0][n]).abs());
    assert!(steps.fold(0.0, f32::max) <= 1.5 * before.fold(0.0, f32::max));
    assert!((48_239..49_000).all(|n| at(&page, n) == 0.0) && at(&page, 48_100) > 0.0);
    assert_eq!(page.told, [(48_256, 2, -1, -1, 0)]);

    // Now a song can be taken, and what is not one leaves it as it is.
    write(b"no song");
    assert!(!load());
    write(&file);
    assert!(load());
    let begins = page.heard[0].len();
    assert!(play());
    page.hear_to(begins + 4_800);
    page.told.clear();
    let pressed = page.heard[0].len();
    // Stop and a scene in one go, and only the last scene counts.
    stop();
    assert!(go(0) && go(1));
    page.hear_to(pressed + 4_800);
    let (frame, what, scene, ..) = page.told[0];
    assert_eq!((frame as usize, what, scene), (pressed + 256, 0, 1));
    assert_eq!(page.told.len(), 1);
    assert!(page.is_scene(1, pressed + 256, 0..4_000));

    // Play and Stop before a block: nothing begins, and the page is told.
    stop();
    page.hear_to(pressed + 9_600);
    page.told.clear();
    assert!(play());
    stop();
    page.hear_to(pressed + 14_400);
    assert_eq!(page.told.len(), 1);
    assert_eq!(page.told[0].1, 2);
}

#[test]
fn no_other_rate_is_taken() {
    assert!(!start(44_100) && output(0).is_null() && !load() && !play());
    assert!(start(48_000) && !output(1).is_null() && output(2).is_null());
}

/// The tunes that the page offers, by name, as `own` in `app.js` reads them.
fn offered() -> Vec<(&'static str, &'static str)> {
    include_str!("../page/index.html")
        .split("<script type=\"text/plain\" data-tune=\"")
        .skip(1)
        .map(|part| {
            let (name, rest) = part.split_once("\">\n").expect("a name and a new line");
            (name, rest.split_once("</script>").expect("an end").0)
        })
        .collect()
}

#[test]
fn the_pages_night_drive_is_the_one_that_the_command_line_writes() {
    let tunes = offered();
    let night_drive = tunes.iter().find(|(name, _)| *name == "Night drive");
    assert_eq!(night_drive.expect("the page has it").1, NIGHT_DRIVE);
}

#[test]
fn every_tune_that_the_page_offers_becomes_a_song() {
    let tunes = offered();
    assert!(tunes.len() >= 3, "{}", tunes.len());
    for (name, words) in tunes {
        let answer = ask(words, compose);
        assert!(answer.starts_with("{\"song\":true,"), "{name}: {answer}");
    }
}
