//! The edit: a list of pieces over sounds that never change.
//!
//! ```text
//!  the file      ├──────────────────────────────┤
//!  after a cut   ├────────┤├────────────────────┤      two pieces of the same samples
//! ```
//!
//! A [`Piece`] says which frames of a sound to play, in which direction and how loud. Cutting a minute out of ten makes two
//! pieces and copies no audio. The list before the edit still says exactly what it said, so Undo has nothing to work out.
//!
//! [`Edit::read`] turns the list into samples. The engine plays with it and the file is saved with it, so what is saved is
//! what was heard.

use std::ops::Range;
use std::sync::Arc;

use cantrips::meter::peak;

use crate::sound::{LowHigh, OUTLINE, Sound};

/// How long the two sides of a join fade into each other when joins are smoothed.
pub const JOIN_MS: usize = 5;
/// How far a place is moved, at most, to reach a zero crossing.
const SNAP_MS: usize = 10;
/// Frames read at once where a whole stretch is looked at.
const BLOCK: usize = 1024;

/// A straight fade over a stretch of a sound, from silence to full level.
///
/// It is written in the sound's own frames and with whole numbers. So a piece can be cut, moved or turned round and each of
/// its samples keeps exactly the level it had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ramp {
    /// The frame of the sound on which the fade begins.
    zero: i64,
    /// Its length in frames.
    length: i64,
    /// Whether it rises towards later frames of the sound, or towards earlier ones.
    later: bool,
}

impl Ramp {
    /// The level at a frame of the sound: 0 before the fade and 1 after it.
    fn level(&self, frame: i64) -> f64 {
        let since = if self.later {
            frame - self.zero
        } else {
            self.zero - frame
        };
        let level = (2 * since + 1) as f64 / (2 * self.length) as f64;
        level.clamp(0.0, 1.0)
    }
}

/// Some frames of a sound, how loud, and in which direction.
#[derive(Clone, Debug)]
pub struct Piece {
    sound: Arc<Sound>,
    from: usize,
    frames: usize,
    backwards: bool,
    gain: f32,
    ramps: Vec<Ramp>,
}

impl Piece {
    /// A whole sound as it is.
    pub fn whole(sound: Arc<Sound>) -> Piece {
        Piece {
            from: 0,
            frames: sound.frames(),
            sound,
            backwards: false,
            gain: 1.0,
            ramps: Vec::new(),
        }
    }

    /// The frame of the sound that the piece plays at its frame `at`. Before its beginning and after its end it goes on.
    fn frame(&self, at: i64) -> i64 {
        if self.backwards {
            (self.from + self.frames) as i64 - 1 - at
        } else {
            self.from as i64 + at
        }
    }

    fn level(&self, frame: i64) -> f32 {
        let ramps: f64 = self.ramps.iter().map(|ramp| ramp.level(frame)).product();
        self.gain * ramps as f32
    }

    /// The two channels at the piece's frame `at`, which can be a little outside of it: a join needs what lies beyond a
    /// cut. Where the sound itself ends, it is read back inwards, so that there is no step.
    fn sample(&self, at: i64) -> [f32; 2] {
        let frame = self.frame(at);
        let level = self.level(frame);
        let last = self.sound.frames() as i64 - 1;
        let inside = if frame < 0 {
            -1 - frame
        } else if frame > last {
            2 * last + 1 - frame
        } else {
            frame
        };
        let inside = inside.clamp(0, last) as usize;
        [0, 1].map(|channel| self.sound.samples(channel)[inside] * level)
    }

    /// The part of it in `range`, counted from its beginning.
    fn part(&self, range: Range<usize>) -> Piece {
        Piece {
            from: if self.backwards {
                self.from + self.frames - range.end
            } else {
                self.from + range.start
            },
            frames: range.len(),
            ..self.clone()
        }
    }

    /// Whether `next` goes on exactly where this ends, so that the two are one piece.
    fn runs_into(&self, next: &Piece) -> bool {
        let meets = if self.backwards {
            next.from + next.frames == self.from
        } else {
            self.from + self.frames == next.from
        };
        meets
            && Arc::ptr_eq(&self.sound, &next.sound)
            && self.backwards == next.backwards
            && self.gain.to_bits() == next.gain.to_bits()
            && self.ramps == next.ramps
    }

    fn join(&mut self, next: &Piece) {
        self.from = self.from.min(next.from);
        self.frames += next.frames;
    }

    /// Whether its first frame is where the sound itself begins, and not a cut.
    fn begins_with_the_sound(&self) -> bool {
        self.frame(-1) < 0 || self.frame(-1) >= self.sound.frames() as i64
    }

    fn ends_with_the_sound(&self) -> bool {
        let after = self.frame(self.frames as i64);
        after < 0 || after >= self.sound.frames() as i64
    }

    /// Fade it as a part of a longer fade of `length` frames that began `before` frames ahead of it.
    fn fade(&mut self, before: usize, length: usize, rising: bool) {
        let (before, length) = (before as i64, length as i64);
        let first = self.frame(0);
        // `towards` is 1 if later frames of the piece are later frames of the sound. In a rising fade the piece's first
        // frame is number `before`; in a falling one it is number `length - 1 - before`, counted from the silent end.
        let towards = if self.backwards { -1 } else { 1 };
        let (number, towards) = if rising {
            (before, towards)
        } else {
            (length - 1 - before, -towards)
        };
        self.ramps.push(Ramp {
            zero: first - towards * number,
            length,
            later: towards > 0,
        });
    }
}

/// The list of pieces, and how it is read.
#[derive(Clone, Debug)]
pub struct Edit {
    rate: u32,
    channels: usize,
    pieces: Vec<Piece>,
    /// The frame each piece begins on, and the end of the last one.
    starts: Vec<usize>,
    /// Whether joins are smoothed.
    smooth: bool,
    /// Whether a cut at the very beginning or end is smoothed too: against silence.
    edges: bool,
}

impl Edit {
    /// A file as it is.
    pub fn of(sound: Arc<Sound>) -> Edit {
        let (rate, channels) = (sound.hertz(), sound.channels());
        Edit::with(rate, channels, true, vec![Piece::whole(sound)])
    }

    fn with(rate: u32, channels: usize, smooth: bool, pieces: Vec<Piece>) -> Edit {
        let mut list: Vec<Piece> = Vec::with_capacity(pieces.len());
        for piece in pieces.into_iter().filter(|piece| piece.frames > 0) {
            match list.last_mut() {
                // Two pieces that are one stretch of the file become one again. That is how a paste where the cut was
                // gives the file back, with no join left to smooth.
                Some(last) if last.runs_into(&piece) => last.join(&piece),
                _ => list.push(piece),
            }
        }
        let mut starts = vec![0];
        starts.extend(list.iter().scan(0, |end, piece| {
            *end += piece.frames;
            Some(*end)
        }));
        Edit {
            rate,
            channels,
            pieces: list,
            starts,
            smooth,
            edges: true,
        }
    }

    fn again(&self, pieces: Vec<Piece>) -> Edit {
        Edit::with(self.rate, self.channels, self.smooth, pieces)
    }

    /// The sample rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// 1 or 2.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The length in frames.
    pub fn frames(&self) -> usize {
        self.starts.last().copied().unwrap_or(0)
    }

    /// The pieces, in order.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The same list, with its joins smoothed or not.
    pub fn smoothed(&self, smooth: bool) -> Edit {
        Edit {
            smooth,
            ..self.clone()
        }
    }

    /// The same list as a part of something longer: its beginning and end are left as they are cut.
    pub fn without_edges(&self) -> Edit {
        Edit {
            edges: false,
            ..self.clone()
        }
    }

    /// The pieces that make up a stretch.
    pub fn slice(&self, range: Range<usize>) -> Vec<Piece> {
        let mut out = Vec::new();
        for (piece, start) in self.pieces.iter().zip(&self.starts) {
            let from = range.start.clamp(*start, start + piece.frames) - start;
            let to = range.end.clamp(*start, start + piece.frames) - start;
            if from < to {
                out.push(piece.part(from..to));
            }
        }
        out
    }

    /// The list with other pieces in place of a stretch.
    pub fn replaced(&self, range: Range<usize>, by: Vec<Piece>) -> Edit {
        let mut pieces = self.slice(0..range.start);
        pieces.extend(by);
        pieces.extend(self.slice(range.end..self.frames()));
        self.again(pieces)
    }

    /// Only this stretch.
    pub fn only(&self, range: Range<usize>) -> Edit {
        self.again(self.slice(range))
    }

    fn changed(&self, range: Range<usize>, change: impl Fn(&mut Piece, usize)) -> Edit {
        let mut pieces = self.slice(range.clone());
        let mut before = 0;
        for piece in &mut pieces {
            change(piece, before);
            before += piece.frames;
        }
        self.replaced(range, pieces)
    }

    /// A stretch at another level.
    pub fn louder(&self, range: Range<usize>, gain: f32) -> Edit {
        self.changed(range, |piece, _| piece.gain *= gain)
    }

    /// A stretch that rises from silence, or falls to it.
    pub fn faded(&self, range: Range<usize>, rising: bool) -> Edit {
        let length = range.len();
        self.changed(range, |piece, before| piece.fade(before, length, rising))
    }

    /// A stretch that plays backwards.
    pub fn reversed(&self, range: Range<usize>) -> Edit {
        let mut pieces = self.slice(range.clone());
        pieces.reverse();
        for piece in &mut pieces {
            piece.backwards = !piece.backwards;
        }
        self.replaced(range, pieces)
    }

    /// The samples from frame `at` on, one slice for each side. After the end there is silence. It allocates nothing, so
    /// the audio thread can call it.
    pub fn read(&self, at: usize, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let mut done = 0;
        // The piece that holds frame `at`.
        let mut index = self.starts.partition_point(|start| *start <= at) - 1;
        while let Some(piece) = self.pieces.get(index).filter(|_| done < frames) {
            let from = at + done - self.starts[index];
            let count = (piece.frames - from).min(frames - done);
            for n in 0..count {
                let [l, r] = self.sample(index, from + n);
                (left[done + n], right[done + n]) = (l, r);
            }
            done += count;
            index += 1;
        }
        left[done..].fill(0.0);
        right[done..].fill(0.0);
    }

    /// Frame `at` of piece `index`, with the join after it.
    fn sample(&self, index: usize, at: usize) -> [f32; 2] {
        let piece = &self.pieces[index];
        let mut out = piece.sample(at as i64);
        if !self.smooth {
            return out;
        }
        let fade = (JOIN_MS * self.rate as usize / 1000).clamp(1, piece.frames);
        // Over the last frames before a join the next piece rises, read from ahead of its own beginning. So its first frame
        // is whole again, and a drum that begins there keeps its attack.
        let left = piece.frames - at;
        if left <= fade {
            let level = (2 * (fade - left) + 1) as f32 / (2 * fade) as f32;
            match self.pieces.get(index + 1) {
                Some(next) => {
                    let coming = next.sample(-(left as i64));
                    out = [0, 1].map(|c| out[c] * (1.0 - level) + coming[c] * level);
                }
                None if piece.ends_with_the_sound() || !self.edges => {}
                None => out = out.map(|x| x * (1.0 - level)),
            }
        }
        // A cut at the very beginning rises from silence.
        if index == 0 && self.edges && at < fade && !piece.begins_with_the_sound() {
            out = out.map(|x| x * (2 * at + 1) as f32 / (2 * fade) as f32);
        }
        out
    }

    /// The largest sample in a stretch.
    pub fn peak(&self, range: Range<usize>) -> f32 {
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        let mut most = 0.0f32;
        for at in range.clone().step_by(BLOCK) {
            let count = BLOCK.min(range.end - at);
            self.read(at, &mut left[..count], &mut right[..count]);
            most = most.max(peak(&left[..count])).max(peak(&right[..count]));
        }
        most
    }

    /// The nearest place where the sound rises through zero, both sides added, or the place itself if there is none near.
    /// Always rising, so that at a join the two sides move the same way.
    pub fn snap(&self, at: usize) -> usize {
        if at == 0 || at >= self.frames() {
            return at.min(self.frames());
        }
        let reach = SNAP_MS * self.rate as usize / 1000;
        let from = at.saturating_sub(reach + 1);
        let count = (at + reach + 1).min(self.frames()) - from;
        let (mut left, mut right) = (vec![0.0; count], vec![0.0; count]);
        self.read(from, &mut left, &mut right);
        let rises = |n: usize| left[n - 1] + right[n - 1] < 0.0 && left[n] + right[n] >= 0.0;
        (1..count)
            .filter(|n| rises(*n))
            .map(|n| from + n)
            .min_by_key(|place| place.abs_diff(at))
            .unwrap_or(at)
    }

    /// What to draw of a channel between two frames: the lowest and the highest sample in each of `out.len()` columns.
    /// Close up it reads the samples; from afar it uses the sounds' outlines.
    pub fn view(&self, channel: usize, range: Range<usize>, out: &mut [LowHigh]) {
        let columns = out.len();
        let place = |column: usize| {
            range.start + (range.len() as u64 * column as u64 / columns.max(1) as u64) as usize
        };
        if range.len() < columns * OUTLINE {
            let (mut left, mut right) = ([0.0; OUTLINE + 1], [0.0; OUTLINE + 1]);
            for (column, point) in out.iter_mut().enumerate() {
                let (from, to) = (place(column), place(column + 1).max(place(column) + 1));
                let count = to - from;
                self.read(from, &mut left[..count], &mut right[..count]);
                let side = if channel == 0 { &left } else { &right };
                *point = side[..count]
                    .iter()
                    .fold([f32::MAX, f32::MIN], |[l, h], x| [l.min(*x), h.max(*x)]);
            }
            return;
        }
        let mut index = self.starts.partition_point(|start| *start <= range.start) - 1;
        for (column, point) in out.iter_mut().enumerate() {
            let (from, to) = (place(column), place(column + 1));
            *point = [0.0; 2];
            while let Some(piece) = self.pieces.get(index) {
                let start = self.starts[index];
                let part =
                    piece.part(from.max(start) - start..(to.min(start + piece.frames)) - start);
                let outline = part.sound.outline(channel);
                if part.frames > 0 {
                    for block in part.from / OUTLINE..=(part.from + part.frames - 1) / OUTLINE {
                        let [low, high] = outline.get(block).copied().unwrap_or_default();
                        let level = part.level((block * OUTLINE + OUTLINE / 2) as i64);
                        *point = [point[0].min(low * level), point[1].max(high * level)];
                    }
                }
                if start + piece.frames >= to {
                    break;
                }
                index += 1;
            }
        }
    }

    /// The whole edit as a sound of its own, at any rate.
    pub fn bake(&self, id: u32, rate: u32, channels: usize) -> Result<Sound, String> {
        let mut sound = Sound::with_room(id, self.rate, self.channels, self.frames());
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        for at in (0..self.frames()).step_by(BLOCK) {
            let count = BLOCK.min(self.frames() - at);
            self.read(at, &mut left[..count], &mut right[..count]);
            sound.push([&left[..count], &right[..count]]);
        }
        if (rate, channels) == (self.rate, self.channels) {
            return Ok(sound.outlined());
        }
        Arc::new(sound).converted(id, rate, channels)
    }

    /// The list as plain numbers, for an engine in another memory that has the same sounds.
    pub fn pack(&self, out: &mut Vec<f64>) {
        let flag = |on: bool| f64::from(u8::from(on));
        out.clear();
        out.extend([self.rate as f64, self.channels as f64, flag(self.smooth)]);
        for piece in &self.pieces {
            out.extend([
                f64::from(piece.sound.id),
                piece.from as f64,
                piece.frames as f64,
                flag(piece.backwards),
                f64::from(piece.gain),
                piece.ramps.len() as f64,
            ]);
            for ramp in &piece.ramps {
                out.extend([ramp.zero as f64, ramp.length as f64, flag(ramp.later)]);
            }
        }
    }

    /// The list from [`Edit::pack`]. `None` if it names a sound that is not in `sounds`, or frames a sound does not have.
    pub fn unpack(numbers: &[f64], sounds: &[Arc<Sound>]) -> Option<Edit> {
        let mut numbers = numbers.iter().copied();
        let mut next = || numbers.next();
        let (rate, channels, smooth) = (next()? as u32, next()? as usize, next()? != 0.0);
        let mut pieces = Vec::new();
        while let Some(id) = next() {
            let sound = sounds.iter().find(|sound| f64::from(sound.id) == id)?;
            let (from, frames) = (next()? as usize, next()? as usize);
            if from + frames > sound.frames() {
                return None;
            }
            pieces.push(Piece {
                sound: Arc::clone(sound),
                from,
                frames,
                backwards: next()? != 0.0,
                gain: next()? as f32,
                ramps: (0..next()? as usize)
                    .map(|_| {
                        Some(Ramp {
                            zero: next()? as i64,
                            length: (next()? as i64).max(1),
                            later: next()? != 0.0,
                        })
                    })
                    .collect::<Option<_>>()?,
            });
        }
        Some(Edit::with(rate, channels, smooth, pieces))
    }

    /// The sounds it uses.
    pub fn sounds(&self) -> impl Iterator<Item = &Arc<Sound>> {
        self.pieces.iter().map(|piece| &piece.sound)
    }
}
