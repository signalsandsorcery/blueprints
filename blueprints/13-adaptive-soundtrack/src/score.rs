//! What plays when: the director, and a wish that is kept until the last moment.
//!
//! `wayfinder-music` decides on which frame a place is left, which bridge follows and where the next place begins. It
//! says so as a list of actions, each with its frame. This module adds one thing: **a wish**, the place the listener
//! wants. The director is asked for it only when the bar on which the old place can be left is about to be reached. Until
//! then a listener can think again as often as they like, and nothing has to be taken back.

use orrery_time::{Frame, Ticks};
use wayfinder::{
    Director, DirectorAction, SegmentRef, SyncRule, ThemeId, TransitionGraph, TransitionKind,
};

use crate::song::DANGER;

/// How long the dial takes to get where it is turned, in seconds. Shorter would be heard as a jump.
const DIAL_SECONDS: f64 = 0.25;

/// A change that will come if nobody thinks again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leaving {
    /// The place that is wanted.
    pub to: usize,
    /// The frame on which the old one is left.
    pub at: Frame,
}

/// The director and the wish. Frames are counted from the beginning of the music.
pub struct Score {
    rate: u32,
    graph: TransitionGraph,
    director: Director,
    wish: ThemeId,
    /// What plays at the frame reached, and since when.
    playing: SegmentRef,
    since: Frame,
    /// The director has decided everything up to and including this frame.
    reached: Frame,
    begun: bool,
    actions: Vec<DirectorAction>,
}

impl Score {
    /// A score that begins in the song's first place. The director's seed is for songs that
    /// wander by themselves; this app has none.
    pub fn new(rate: u32, graph: TransitionGraph) -> Score {
        let first = graph.initial_theme();
        Score {
            rate,
            director: Director::new(graph.clone(), 1),
            graph,
            wish: first,
            playing: SegmentRef::Theme(first),
            since: 0,
            reached: 0,
            begun: false,
            // Room for everything that can happen in one step, so that none is asked for while it plays.
            actions: Vec::with_capacity(256),
        }
    }

    /// Wish for a place. The last wish counts. False if there is no such place.
    pub fn wish(&mut self, place: usize) -> bool {
        let known = ThemeId(place as u32);
        let there = self.graph.theme(known).is_some();
        if there {
            self.wish = known;
        }
        there
    }

    /// The place that is wished for.
    pub fn wanted(&self) -> usize {
        self.wish.0 as usize
    }

    /// Turn the danger dial, from 0 to 1. It is heard from the next frame that is not decided yet.
    pub fn danger(&mut self, value: f32) -> bool {
        let over = (DIAL_SECONDS * f64::from(self.rate)) as Frame;
        self.director
            .set_macro(DANGER, value, self.reached, over)
            .is_ok()
    }

    /// The length in frames of what plays now.
    fn length(&self) -> Frame {
        match self.playing {
            SegmentRef::Theme(id) => {
                let theme = self.graph.theme(id);
                theme.map_or(0, |t| t.tempo_map.frame_at(t.length_ticks))
            }
            SegmentRef::Bridge(id) => {
                let bridge = self.graph.bridge(id);
                bridge.map_or(0, |b| b.tempo_map.frame_at(b.length_ticks))
            }
        }
    }

    /// The change that will come, if one is wished for and nothing else is under way.
    ///
    /// The director works out the same frame when it is asked, but it does not tell it before the change is due, and a
    /// page wants to count down to it. The self-test holds the two against each other.
    pub fn leaving(&self) -> Option<Leaving> {
        Some(self.plan()?.0)
    }

    /// The change, and by which frame the director has to be asked: earlier if the bridge has a pickup.
    fn plan(&self) -> Option<(Leaving, Frame)> {
        let SegmentRef::Theme(here) = self.playing else {
            return None;
        };
        if here == self.wish {
            return None;
        }
        let theme = self.graph.theme(here)?;
        let edge = self.graph.edge(here, self.wish);
        let pickup = match edge.map(|e| e.kind) {
            Some(TransitionKind::Bridge(id)) => {
                let bridge = self.graph.bridge(id)?;
                bridge.tempo_map.frame_at(bridge.pre_entry_ticks)
            }
            _ => 0,
        };
        let map = &theme.tempo_map;
        let from = self.reached + 1 + pickup;
        let tick: Ticks = map.tick_at_or_after(from.saturating_sub(self.since));
        let end = theme.length_ticks;
        let at = match edge.and_then(|e| e.sync).unwrap_or(theme.default_sync) {
            SyncRule::Immediate => from,
            SyncRule::Grid(grid) => {
                self.since + map.frame_at(map.next_grid(tick - 1, grid).min(end))
            }
            SyncRule::NextCue => {
                let cue = theme.exit_cues.iter().copied().find(|cue| *cue >= tick);
                self.since + map.frame_at(cue.unwrap_or(end))
            }
            _ => self.since + map.frame_at(end),
        };
        // Too late for this round's last chance: the wish waits for the next round.
        let ask = at.checked_sub(pickup).filter(|ask| *ask > self.reached)?;
        let to = self.wish.0 as usize;
        Some((Leaving { to, at }, ask))
    }

    /// Decide everything up to and including frame `to`, and hand over what has to be done.
    pub fn advance(&mut self, to: Frame, mut take: impl FnMut(&DirectorAction)) {
        while self.reached < to || !self.begun {
            self.begun = true;
            match self.plan() {
                Some((leaving, ask)) if ask <= to => {
                    // Right before the bar. The wish becomes an order, and the director decides up to the bar at once.
                    self.step(ask - 1, &mut take);
                    // It fails only for a place that does not exist.
                    let _ = self.director.request_transition(self.wish, leaving.at);
                    self.step(leaving.at, &mut take);
                }
                _ => {
                    // Not over the end of what plays: after it the wish may have its turn.
                    let end = (self.since + self.length()).max(self.reached + 1);
                    self.step(to.min(end), &mut take);
                }
            }
        }
    }

    fn step(&mut self, to: Frame, take: &mut impl FnMut(&DirectorAction)) {
        self.reached = self.reached.max(to);
        self.director.advance_to(self.reached, &mut self.actions);
        for action in self.actions.drain(..) {
            if let DirectorAction::StartSegment {
                segment, at_frame, ..
            } = action
            {
                (self.playing, self.since) = (segment, at_frame);
            }
            take(&action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{music, song::Song};

    const RATE: u32 = 48_000;
    const CAMP: usize = 0;
    const FOREST: usize = 1;
    const KEEP: usize = 2;
    const RAVINE: usize = 3;

    fn score() -> Score {
        let song = Song::parse(music::MANIFEST).unwrap();
        Score::new(RATE, song.directions(RATE, |_, _| 0, |_| 0).unwrap())
    }

    /// Advance in steps of `by` frames and note every start: the place, or the bridge as 100 and its number.
    fn run(score: &mut Score, to: Frame, by: Frame) -> Vec<(u32, Frame)> {
        let mut starts = Vec::new();
        while score.reached < to {
            score.advance((score.reached + by).min(to), |action| {
                if let DirectorAction::StartSegment {
                    segment, at_frame, ..
                } = action
                {
                    let number = match segment {
                        SegmentRef::Theme(id) => id.0,
                        SegmentRef::Bridge(id) => 100 + id.0,
                    };
                    starts.push((number, *at_frame));
                }
            });
        }
        starts
    }

    /// The frames of so many bars of a place, rounded up as the tempo map does.
    fn bars(bpm: u64, eighths: u64, count: u64) -> Frame {
        (count * eighths * 30 * u64::from(RATE)).div_ceil(bpm)
    }

    #[test]
    fn a_place_is_left_on_its_next_bar_and_the_next_one_begins_after_the_bridge() {
        let mut score = score();
        run(&mut score, 200_000, 128);
        score.wish(FOREST);
        // Camp: 84 beats a minute, eight eighths to the bar. Frame 200,000 is in the second bar.
        let bar = bars(84, 8, 2);
        assert_eq!(
            score.leaving(),
            Some(Leaving {
                to: FOREST,
                at: bar
            })
        );
        let starts = run(&mut score, 600_000, 128);
        let forest = bar + bars(108, 6, 1);
        assert_eq!(starts[0].1, bar);
        assert!(starts[0].0 >= 100);
        assert_eq!(starts[1], (FOREST as u32, forest));
    }

    #[test]
    fn a_wish_can_be_changed_until_the_bar_and_one_made_on_a_bridge_is_not_lost() {
        let mut score = score();
        run(&mut score, 200_000, 128);
        score.wish(KEEP);
        run(&mut score, 270_000, 128);
        score.wish(CAMP);
        assert_eq!(score.leaving(), None);
        // The camp's bars go on: nothing was left.
        assert!(run(&mut score, 500_000, 128).is_empty());
        score.wish(KEEP);
        let bar = bars(84, 8, 4);
        run(&mut score, bar + 1_000, 128);
        assert!(matches!(score.playing, SegmentRef::Bridge(_)));
        score.wish(RAVINE);
        assert_eq!(score.leaving(), None);
        let starts = run(&mut score, bar + 400_000, 128);
        let keep = bar + bars(120, 7, 1);
        assert_eq!(starts[0], (KEEP as u32, keep));
        // One bar of the keep, because a place that is reached is heard for a bar at least.
        assert_eq!(starts[1].1, keep + bars(120, 7, 1));
        assert_eq!(starts[2].0, RAVINE as u32);
    }

    #[test]
    fn the_size_of_the_steps_changes_nothing() {
        let play = |by| {
            let mut score = score();
            let mut starts = run(&mut score, 700_000, by);
            score.wish(RAVINE);
            starts.extend(run(&mut score, 3_000_000, by));
            starts
        };
        let whole = play(3_000_000);
        assert!(whole.len() > 5, "{whole:?}");
        for by in [1, 128, 4_097] {
            assert_eq!(play(by), whole);
        }
    }
}
