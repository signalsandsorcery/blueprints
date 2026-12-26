//! The sound of a plan, and the player that goes round with it while it changes.
//!
//! ```text
//!  control                          audio (the device's callback)
//!  ───────                          ─────────────────────────────
//!  Control ──── orders ─── ring ─►  what is heard now ──┐
//!          ◄── where it is ─ ring ─  what comes after it ┴─► Join ──► device
//! ```
//!
//! [`render`] is the whole sound: at any place it reads the take that the plan names, and joins it to the next one in the
//! 10 ms before a cut. The player and the saved file both use it, so they cannot differ.
//!
//! The player has one more join of its own. Whatever changes, a cut that is dragged, Play, Stop, another place, is the same
//! thing to it: what is heard now goes, and what comes after it is joined to it.
//!
//! The audio side works in steps of [`STEP`] frames, however large the device's blocks are. It never allocates, frees, locks
//! or waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::join::Join;
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::plan::Plan;
use crate::takes::Takes;

/// The audio side works in steps of this many frames.
pub const STEP: usize = 64;
/// Orders that can wait for the next step.
const ORDERS: usize = 64;
/// Reports that can wait to be read.
const REPORTS: usize = 256;
/// Reports a second while it plays. In between, whoever shows the place counts on.
const REPORTS_A_SECOND: u32 = 20;

/// A plan for these takes: the first one from the beginning to the end, and every cut joined in 10 ms.
pub fn plan(takes: &Takes) -> Plan {
    Plan::new(takes.frames(), Join::new(takes.rate()))
}

/// What is heard of the takes with this plan, from the frame `place` on. `out` must not reach past the end.
pub fn render(takes: &Takes, plan: &Plan, place: usize, out: &mut [f32]) {
    let join = plan.join();
    let (mut at, mut out) = (place, out);
    for n in plan.piece_at(place)..plan.pieces().len() {
        if out.is_empty() {
            return;
        }
        let cut = plan.end(n);
        let count = out.len().min(cut.saturating_sub(at));
        let (now, later) = out.split_at_mut(count);
        let take = |n: usize| {
            let piece = plan.pieces().get(n)?;
            takes.take(piece.take.into()).get(at..at + count)
        };
        let Some(goes) = take(n) else {
            return;
        };
        match take(n + 1) {
            Some(comes) => {
                for (i, x) in now.iter_mut().enumerate() {
                    *x = join.mix(goes[i], comes[i], (cut - at - i) as i64);
                }
            }
            // The last piece. Every take is silent at its end, so nothing has to be joined to the next round.
            None => now.copy_from_slice(goes),
        }
        (at, out) = (at + count, later);
    }
}

/// The whole round as one sound, to be saved.
pub fn bounce(takes: &Takes, plan: &Plan) -> Vec<f32> {
    let mut round = vec![0.0; takes.frames()];
    render(takes, plan, 0, &mut round);
    round
}

/// What the control side asks for. It happens at the start of the next step.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "a plan goes to the audio thread as it is: behind a pointer, that thread would have to free it"
)]
enum Order {
    Takes(Arc<Takes>),
    Plan(Plan),
    Play(bool),
    Seek(usize),
}

/// From this output frame on, this is what is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The place in the round. It is negative in the 10 ms in which the first note is waited for.
    pub at: i64,
    /// Whether it plays.
    pub plays: bool,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    unread: AtomicU64,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    /// The takes, and those before them that the audio side may still hold. One handle of each stays here, so that no memory
    /// is freed on the audio thread.
    takes: Vec<Arc<Takes>>,
    shared: Arc<Shared>,
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Reports that found the queue full because nobody read them. It should stay 0.
    pub fn unread(&self) -> u64 {
        self.shared.unread.load(Ordering::Relaxed)
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Take these takes, the first one from the beginning to the end, and stand at the beginning.
    pub fn set_takes(&mut self, takes: Takes) -> Result<(), String> {
        if takes.rate() != self.rate {
            return Err(format!(
                "the takes are at {} Hz and the device at {} Hz",
                takes.rate(),
                self.rate
            ));
        }
        if takes.frames() == 0 {
            return Err("there is no sound in the takes".into());
        }
        self.takes.retain(|takes| Arc::strong_count(takes) > 1);
        let takes = Arc::new(takes);
        self.takes.push(Arc::clone(&takes));
        self.order(Order::Takes(takes))
    }

    /// Hear this plan from now on.
    pub fn set_plan(&mut self, plan: &Plan) -> Result<(), String> {
        if self
            .takes
            .last()
            .is_none_or(|t| t.frames() != plan.frames())
        {
            return Err("the plan is for other takes".into());
        }
        self.order(Order::Plan(*plan))
    }

    /// Play on from where it stands, round and round.
    pub fn play(&mut self) -> Result<(), String> {
        self.order(Order::Play(true))
    }

    /// Stand still.
    pub fn stop(&mut self) -> Result<(), String> {
        self.order(Order::Play(false))
    }

    /// Go to a frame of the round, playing or not.
    pub fn seek(&mut self, at: usize) -> Result<(), String> {
        self.order(Order::Seek(at))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// Something that is heard: takes with a plan, from a place on. Or nothing, and then the place is where it would go on.
#[derive(Clone)]
struct Voice {
    takes: Option<Arc<Takes>>,
    plan: Plan,
    /// Before 0 there is silence. After the end it is 0 again.
    at: i64,
    plays: bool,
}

impl Voice {
    /// The next frames of it. Nothing here frees memory: the control side holds the takes too.
    fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let Some(takes) = self.takes.as_ref().filter(|_| self.plays) else {
            return;
        };
        let (frames, mut done) = (takes.frames(), 0);
        while done < out.len() {
            let left = out.len() - done;
            let Ok(at) = usize::try_from(self.at) else {
                let wait = left.min(self.at.unsigned_abs() as usize);
                self.at += wait as i64;
                done += wait;
                continue;
            };
            let count = left.min(frames - at);
            render(takes, &self.plan, at, &mut out[done..done + count]);
            done += count;
            self.at = ((at + count) % frames) as i64;
        }
    }
}

/// What comes after the sound that is heard.
struct Next {
    voice: Voice,
    /// The frames until the cut.
    left: usize,
    /// It is silence, and stands where the sound before it was over.
    stands: bool,
}

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    reports: Producer<Report>,
    join: Join,
    /// What is heard now.
    now: Voice,
    /// What is joined to it.
    next: Option<Next>,
    /// What has been asked for, and whether that is something else than what is heard or comes.
    asked: Voice,
    /// Whether it was asked to go to a place. Without that, a new plan is heard from the place where the old one is.
    moved: bool,
    changed: bool,
    /// The step that is being handed out, and how much of it has been.
    step: [f32; STEP],
    used: usize,
    /// The output frame of the next step, and the one of the last report.
    frame: u64,
    reported: u64,
    every: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn obey(&mut self, order: Order) {
        match order {
            Order::Takes(takes) => {
                self.asked = Voice {
                    plan: plan(&takes),
                    takes: Some(takes),
                    at: 0,
                    plays: false,
                };
                self.moved = true;
            }
            Order::Plan(plan) => {
                // One that was made for other takes comes too late.
                if plan.frames() != self.asked.plan.frames() {
                    return;
                }
                self.asked.plan = plan;
            }
            Order::Play(plays) => self.asked.plays = plays && self.asked.takes.is_some(),
            Order::Seek(at) => {
                let last = self.asked.plan.frames().saturating_sub(1);
                self.asked.at = at.min(last) as i64;
                self.moved = true;
            }
        }
        self.changed = true;
    }

    /// Begin to join what was asked for to what is heard.
    fn change(&mut self) {
        self.changed = false;
        let lead = self.join.frames();
        let mut next = self.asked.clone();
        if next.plays && (self.moved || !self.now.plays) {
            // It comes in before the place it was asked for, so that a note there keeps its attack.
            next.at = if self.moved { next.at } else { self.now.at } - lead as i64;
        } else if !self.moved {
            next.at = self.now.at;
        }
        if self.now.plays || next.plays {
            self.next = Some(Next {
                stands: !next.plays && !self.moved,
                voice: next,
                left: lead,
            });
        } else {
            self.now = next;
        }
        self.moved = false;
    }

    fn tell(&mut self) {
        let heard = self.next.as_ref().map_or(&self.now, |next| &next.voice);
        let report = Report {
            frame: self.frame,
            at: heard.at,
            plays: heard.plays,
        };
        self.reported = self.frame;
        if self.reports.push(report).is_err() {
            self.shared.unread.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Render the next step.
    fn next_step(&mut self) {
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        // While one change is being joined, the next one waits, and only the last of those that wait is heard.
        if self.changed && self.next.is_none() {
            self.change();
            self.tell();
        }
        let mut done = 0;
        if let Some(mut next) = self.next.take() {
            let count = next.left.min(STEP);
            let mut comes = [0.0; STEP];
            self.now.fill(&mut self.step[..count]);
            next.voice.fill(&mut comes[..count]);
            for (i, x) in self.step[..count].iter_mut().enumerate() {
                *x = self.join.mix(*x, comes[i], (next.left - i) as i64);
            }
            next.left -= count;
            if next.left > 0 {
                self.next = Some(next);
            } else {
                if next.stands {
                    next.voice.at = self.now.at.max(0);
                }
                self.now = next.voice;
            }
            done = count;
        }
        self.now.fill(&mut self.step[done..]);
        self.frame += STEP as u64;
        if self.now.plays && self.frame >= self.reported + self.every {
            self.tell();
        }
    }

    /// Fill `out` (interleaved, `channels` wide). A take is one channel and is heard on all of them.
    fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_exact_mut(channels) {
            if self.used == STEP {
                self.next_step();
                self.used = 0;
            }
            frame.fill(self.step[self.used]);
            self.used += 1;
        }
        self.shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    ready: mpsc::Sender<Control>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let (control, audio) = build(granted.rate);
        self.audio = Some(audio);
        let _ = self.ready.send(control);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        match self.audio.as_mut() {
            Some(audio) => audio.fill(io.output, io.channels.max(1)),
            None => io.output.fill(0.0),
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Control>) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// one channel.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 1, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())?;
    Ok((renderer, control))
}

fn build(rate: u32) -> (Control, Audio) {
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let shared = Arc::new(Shared::default());
    let join = Join::new(rate);
    let nothing = Voice {
        takes: None,
        plan: Plan::new(0, join),
        at: 0,
        plays: false,
    };
    let control = Control {
        rate,
        orders: order,
        reports,
        takes: Vec::new(),
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        orders,
        reports: report,
        join,
        now: nothing.clone(),
        next: None,
        asked: nothing,
        moved: false,
        changed: false,
        step: [0.0; STEP],
        used: STEP,
        frame: 0,
        reported: 0,
        every: u64::from(rate / REPORTS_A_SECOND),
        shared,
    };
    (control, audio)
}
