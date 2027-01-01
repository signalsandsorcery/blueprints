//! The player on the audio thread: one song, what plays of it, and what comes after the fade.
//!
//! Minstrel plays the song and joins its scenes. This says from which scene it begins, fades it out, and tells the page on
//! which frame each scene began. Everything that asks for memory happens in the functions that the page calls between two
//! blocks; [`Deck::render`] and [`Deck::next_report`] ask for none and free none.

use std::collections::VecDeque;
use std::sync::Arc;

use aethergate_web::WebRunner;
use minstrel_engine::song::{Ending, PlayableSong, open_song};
use minstrel_engine::{MinstrelControls, SceneCode};
use song_from_text::band::RATE;

/// The most frames of one block: what browsers ask a worklet for.
pub const MAX_FRAMES: usize = 128;
/// How long a fade out is, in frames: 5 ms.
const FADE: usize = RATE as usize / 200;
/// Room for reports. A block makes at most a few, and the page takes them after every block.
const REPORTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Begins {
        scene: usize,
        /// Its place in the order.
        place: usize,
        frames: u64,
    },
    Waits {
        scene: Option<usize>,
        /// The output frame on which it will begin.
        at: u64,
    },
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub what: What,
    /// The output frame it is about.
    pub frame: u64,
    /// From 1 up.
    pub number: i32,
}

/// The song from one of its places on.
struct Playing {
    runner: WebRunner,
    controls: Arc<MinstrelControls>,
    /// The place that sounds, and the output frame on which it began. `None` before the first block.
    place: Option<(usize, u64)>,
    /// The place that the listener asked for last, until it begins.
    wish: Option<usize>,
    /// The number of the player's last answer to a wish.
    answered: u32,
    /// How many frames of the fade out are left.
    fade: Option<usize>,
}

pub struct Deck {
    song: Option<PlayableSong>,
    /// How many frames each scene lasts, from its beginning to the beginning of the next one.
    lengths: Vec<u64>,
    now: Option<Playing>,
    /// What begins when `now` has faded out.
    next: Option<Playing>,
    /// What is over: it is let go between two blocks, not in one. After one press at most two can be, the one that faded
    /// out and the one that came then and played to its end.
    over: Vec<Playing>,
    /// Frames rendered since the deck was made.
    frame: u64,
    out: [[f32; MAX_FRAMES]; 2],
    /// What happened, and on which output frame.
    reports: VecDeque<(What, u64)>,
    report: Option<Report>,
    count: i32,
}

impl Deck {
    pub fn new(rate: u32) -> Option<Deck> {
        (rate == RATE).then(|| Deck {
            song: None,
            lengths: Vec::new(),
            now: None,
            next: None,
            over: Vec::with_capacity(2),
            frame: 0,
            out: [[0.0; MAX_FRAMES]; 2],
            reports: VecDeque::with_capacity(REPORTS),
            report: None,
            count: 0,
        })
    }

    pub fn load(&mut self, file: &[u8]) -> bool {
        if self.now.is_some() {
            return false;
        }
        self.over.clear();
        let Ok(song) = open_song(file) else {
            return false;
        };
        // A transition of these songs is the beginning of the next scene, so a scene is over where its way out begins.
        let scenes = 0..song.song().scenes.len();
        let end = |scene| {
            song.song()
                .join(Some(scene), None)
                .map(|join| join.leave_at as u64)
        };
        let lengths: Option<Vec<u64>> = scenes.map(end).collect();
        let Some(lengths) = lengths else {
            return false;
        };
        (self.song, self.lengths) = (Some(song), lengths);
        true
    }

    /// Plays the song from a place on, after what plays now has faded out.
    pub fn play(&mut self, place: usize) -> bool {
        self.over.clear();
        let song = self.song.as_ref().and_then(|song| song.starting_at(place));
        let Some(song) = song else {
            return false;
        };
        let controls = Arc::new(MinstrelControls::default());
        let process = song.start(Ending::Stop, Arc::clone(&controls));
        self.stop();
        self.next = Some(Playing {
            runner: WebRunner::new(Box::new(process), RATE, 2, MAX_FRAMES as u32),
            controls,
            place: None,
            wish: None,
            answered: 0,
            fade: None,
        });
        true
    }

    pub fn go(&mut self, scene: usize) -> bool {
        let Some(song) = &self.song else {
            return false;
        };
        let places = song.places();
        let playing = self.now.as_mut().filter(|now| now.fade.is_none());
        let here = playing.as_ref().and_then(|now| now.place).map(|(at, _)| at);
        // The place that plays, else the next one of that scene, else its first.
        let has = |place: &usize| places[*place] == scene;
        let place = (here.unwrap_or(0)..places.len()).find(has);
        let Some(place) = place.or_else(|| (0..places.len()).find(has)) else {
            return false;
        };
        // After the last scene only its ringing is left, and nothing can follow that.
        let rings = |now: &&mut Playing| {
            now.wish.is_none()
                && now.place.is_some_and(|(at, begun)| {
                    at + 1 == places.len() && begun + self.lengths[places[at]] <= self.frame
                })
        };
        let Some(now) = playing.filter(|now| !rings(now)) else {
            return self.play(place);
        };
        now.wish = Some(place);
        now.ask(song);
        true
    }

    pub fn stop(&mut self) {
        self.over.clear();
        let waited = self.next.take().is_some();
        if let Some(now) = &mut self.now {
            now.fade.get_or_insert(FADE);
        } else if waited && self.reports.len() < REPORTS {
            self.reports.push_back((What::Rest, self.frame));
        }
    }

    pub fn output(&self, channel: usize) -> Option<&[f32]> {
        self.out.get(channel).map(<[f32; MAX_FRAMES]>::as_slice)
    }

    pub fn render(&mut self, frames: usize) {
        for side in &mut self.out {
            side[..frames].fill(0.0);
        }
        if self.now.is_none() {
            self.now = self.next.take();
        }
        let from = self.frame;
        self.frame += frames as u64;
        let (Some(now), Some(song)) = (&mut self.now, &self.song) else {
            return;
        };

        now.runner.render_quantum(frames);
        for (channel, side) in self.out.iter_mut().enumerate() {
            if let Some(sound) = now.runner.planar_out_channel(channel, MAX_FRAMES) {
                side[..frames].copy_from_slice(&sound[..frames]);
            }
        }
        let mut faded = false;
        if let Some(left) = &mut now.fade {
            for side in &mut self.out {
                for (at, sample) in side[..frames].iter_mut().enumerate() {
                    *sample *= left.saturating_sub(at + 1) as f32 / FADE as f32;
                }
            }
            *left = left.saturating_sub(frames);
            faded = *left == 0;
        }

        // Which scenes began in this block. Each one begins where the one before it is over.
        let mut tell = |what, frame| {
            if self.reports.len() < REPORTS {
                self.reports.push_back((what, frame));
            }
        };
        let places = song.places();
        let current = now.controls.current_theme().map(|theme| theme.0 as usize);
        if let Some(place) = current
            && now.place.is_none_or(|(before, _)| before != place)
        {
            let begins = now
                .place
                .map_or(from, |(before, begun)| begun + self.lengths[places[before]]);
            now.place = Some((place, begins));
            now.wish = now.wish.filter(|wish| *wish != place);
            let scene = places[place];
            let begun = What::Begins {
                scene,
                place,
                frames: self.lengths[scene],
            };
            tell(begun, begins);
        }

        // The player's answer to a wish.
        let answer = now.controls.scene_report();
        if answer.serial != now.answered
            && let Some((place, begun)) = now.place
        {
            now.answered = answer.serial;
            let at = begun + self.lengths[places[place]];
            match answer.code {
                SceneCode::Queued => {
                    let scene = now.wish.map(|wish| places[wish]);
                    tell(What::Waits { scene, at }, from);
                }
                _ => {
                    now.wish = None;
                    tell(What::Waits { scene: None, at }, from);
                }
            }
        }

        if faded || now.controls.is_finished() {
            self.over.extend(self.now.take());
            if self.next.is_none() {
                tell(What::Rest, self.frame);
            }
        }
    }

    pub fn next_report(&mut self) -> bool {
        self.report = self.reports.pop_front().map(|(what, frame)| {
            // The page looks at a report only if its number is new.
            self.count = self.count % 1_000_000 + 1;
            let number = self.count;
            Report {
                what,
                frame,
                number,
            }
        });
        self.report.is_some()
    }

    pub fn report(&self) -> Option<Report> {
        self.report
    }
}

impl Playing {
    /// Asks the player for the place that the listener wants.
    fn ask(&self, song: &PlayableSong) {
        if let Some(theme) = self.wish.and_then(|wish| song.theme(wish)) {
            self.controls.request_theme(theme);
        }
    }
}
