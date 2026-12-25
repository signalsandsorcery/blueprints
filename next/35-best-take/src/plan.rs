//! Which take is heard from where. A [`Plan`] is a list of pieces that follow each other without a gap, from the first frame
//! to the last. It holds no sound, so changing it is cheap, and undoing a change is putting the last plan back.
//!
//! A piece lasts at least as long as a join. So each cut has its whole join to itself, however fast a hand moves.

use cantrips::join::Join;

/// How many takes there are.
pub const TAKES: usize = 3;
/// The most pieces. A plan has a fixed size, so that it can go to the audio thread as it is.
pub const MOST_PIECES: usize = 64;
/// How many changes can be undone.
const UNDO: usize = 1_000;

/// From this frame on, this take is heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    /// Its first frame.
    pub from: u32,
    /// The take: 0, 1 or 2.
    pub take: u8,
}

/// The pieces, in order. The first one begins on frame 0, and two neighbours are never from the same take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    frames: u32,
    join: Join,
    count: usize,
    pieces: [Piece; MOST_PIECES],
}

impl Plan {
    /// The first take from the beginning to the end. Each cut will be joined like this.
    pub fn new(frames: usize, join: Join) -> Plan {
        // Takes are at most ten minutes long, so that a frame fits into 32 bits: see `takes`.
        Plan {
            frames: frames as u32,
            join,
            count: 1,
            pieces: [Piece::default(); MOST_PIECES],
        }
    }

    /// How many frames it lasts.
    pub fn frames(&self) -> usize {
        self.frames as usize
    }

    /// How its cuts are joined.
    pub fn join(&self) -> Join {
        self.join
    }

    /// The frames of the shortest piece.
    pub fn shortest(&self) -> usize {
        self.join.frames().max(1)
    }

    /// The pieces, in order.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces[..self.count]
    }

    /// The frame a piece ends before.
    pub fn end(&self, piece: usize) -> usize {
        let next = self.pieces().get(piece + 1);
        next.map_or(self.frames, |next| next.from) as usize
    }

    /// The piece that is heard on a frame.
    pub fn piece_at(&self, frame: usize) -> usize {
        self.pieces()
            .partition_point(|piece| piece.from as usize <= frame)
            .max(1)
            - 1
    }

    /// Hear the stretch from one frame up to another from this take. What would be left of a neighbour and is too short to
    /// be a piece goes with it.
    pub fn use_take(&self, take: usize, from: usize, to: usize) -> Result<Plan, String> {
        if take >= TAKES {
            return Err(format!("there are {TAKES} takes"));
        }
        let to = to.min(self.frames());
        let shortest = self.shortest();
        if to.saturating_sub(from) < shortest {
            return Err("a stretch lasts at least a hundredth of a second".into());
        }
        let (first, last) = (self.piece_at(from), self.piece_at(to - 1));
        let begins = self.pieces[first].from as usize;
        let from = if from - begins < shortest {
            begins
        } else {
            from
        };
        let ends = self.end(last);
        let to = if ends - to < shortest { ends } else { to };

        let new = Piece {
            from: from as u32,
            take: take as u8,
        };
        // What is left of the last piece goes on after the new one.
        let rest = (to < ends).then_some(Piece {
            from: to as u32,
            take: self.pieces[last].take,
        });
        let before = self.pieces().iter().filter(|p| (p.from as usize) < from);
        let after = self.pieces()[last + 1..].iter();
        let mut plan = Plan {
            count: 0,
            pieces: [Piece::default(); MOST_PIECES],
            ..*self
        };
        for piece in before.chain([&new]).chain(&rest).chain(after) {
            plan.push(*piece)?;
        }
        Ok(plan)
    }

    /// Add a piece at the end, unless it only goes on with the take that is there.
    fn push(&mut self, piece: Piece) -> Result<(), String> {
        if self.pieces().last().is_some_and(|p| p.take == piece.take) {
            return Ok(());
        }
        let place = self
            .pieces
            .get_mut(self.count)
            .ok_or_else(|| format!("there is room for {MOST_PIECES} pieces"))?;
        *place = piece;
        self.count += 1;
        Ok(())
    }

    /// Move the cut before a piece. It stops where one of the two pieces beside it would be too short.
    pub fn move_cut(&self, piece: usize, to: usize) -> Plan {
        let mut plan = *self;
        if piece == 0 || piece >= self.count {
            return plan;
        }
        let first = self.pieces[piece - 1].from as usize + self.shortest();
        let last = self.end(piece) - self.shortest();
        plan.pieces[piece].from = to.clamp(first, last) as u32;
        plan
    }
}

/// A plan and those before it.
#[derive(Clone, Debug)]
pub struct History {
    plan: Plan,
    before: Vec<Plan>,
    /// While a cut is held: the plan before it moved, and the piece behind it.
    held: Option<(Plan, usize)>,
}

impl History {
    /// Begin with this plan.
    pub fn new(plan: Plan) -> History {
        History {
            plan,
            before: Vec::new(),
            held: None,
        }
    }

    /// The plan as it is now.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Hear a stretch from a take, as [`Plan::use_take`].
    pub fn use_take(&mut self, take: usize, from: usize, to: usize) -> Result<(), String> {
        self.let_go();
        let next = self.plan.use_take(take, from, to)?;
        self.change(next);
        Ok(())
    }

    /// Take hold of the cut before a piece.
    pub fn hold(&mut self, piece: usize) {
        self.let_go();
        self.held = (piece > 0 && piece < self.plan.count).then_some((self.plan, piece));
    }

    /// Move the cut that is held.
    pub fn drag(&mut self, to: usize) {
        if let Some((_, piece)) = self.held {
            self.plan = self.plan.move_cut(piece, to);
        }
    }

    /// Let go of the cut. The whole way it went is one change.
    pub fn let_go(&mut self) {
        if let Some((before, _)) = self.held.take() {
            let moved = std::mem::replace(&mut self.plan, before);
            self.change(moved);
        }
    }

    fn change(&mut self, next: Plan) {
        if next == self.plan {
            return;
        }
        if self.before.len() == UNDO {
            self.before.remove(0);
        }
        self.before.push(std::mem::replace(&mut self.plan, next));
    }

    /// Whether there is something to undo.
    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    /// Take the last change back. False if there is none.
    pub fn undo(&mut self) -> bool {
        self.let_go();
        self.before.pop().map(|plan| self.plan = plan).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(plan: &Plan) -> Vec<(u32, u8)> {
        plan.pieces().iter().map(|p| (p.from, p.take)).collect()
    }

    #[test]
    fn a_stretch_is_cut_in_and_joins_its_own_take() {
        let plan = Plan::new(1_000, Join::over(10));
        let plan = plan.use_take(1, 200, 400).unwrap();
        assert_eq!(list(&plan), [(0, 0), (200, 1), (400, 0)]);
        // Next to it, from the same take: one piece.
        let longer = plan.use_take(1, 400, 500).unwrap();
        assert_eq!(list(&longer), [(0, 0), (200, 1), (500, 0)]);
        // Across everything.
        let whole = longer.use_take(2, 0, 1_000).unwrap();
        assert_eq!(list(&whole), [(0, 2)]);
        // In the middle of a piece, and its own take again.
        let inside = longer.use_take(2, 300, 310).unwrap();
        assert_eq!(
            list(&inside),
            [(0, 0), (200, 1), (300, 2), (310, 1), (500, 0)]
        );
        assert_eq!(inside.use_take(1, 300, 310).unwrap(), longer);
        assert_eq!(longer.use_take(1, 300, 310).unwrap(), longer);
    }

    #[test]
    fn nothing_is_left_that_is_shorter_than_a_piece() {
        let plan = Plan::new(1_000, Join::over(10))
            .use_take(1, 200, 400)
            .unwrap();
        assert_eq!(list(&plan.use_take(2, 209, 391).unwrap())[1], (200, 2));
        assert_eq!(list(&plan.use_take(2, 209, 391).unwrap())[2], (400, 0));
        assert_eq!(list(&plan.use_take(2, 210, 390).unwrap()).len(), 5);
        assert_eq!(
            list(&plan.use_take(2, 5, 995).unwrap()),
            [(0, 2)],
            "the ends too"
        );
        assert!(plan.use_take(2, 300, 309).is_err());
        assert!(plan.use_take(2, 995, 2_000).is_err());
        assert!(plan.use_take(3, 300, 400).is_err());
        // Any stretches at all: the pieces stay in order, long enough, and from another take each.
        let (mut plan, mut state) = (plan, 1u32);
        for _ in 0..20_000 {
            let mut next = |most: u32| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((state >> 16) % most) as usize
            };
            let (take, from, long) = (next(3), next(1_000), next(60));
            let before = plan;
            if let Ok(next) = plan.use_take(take, from, from + long) {
                let middle = from + long.min(1_000 - from) / 2;
                assert_eq!(usize::from(next.pieces()[next.piece_at(middle)].take), take);
                plan = next;
            }
            plan = plan.move_cut(next(8), next(1_100));
            for (n, piece) in plan.pieces().iter().enumerate() {
                assert!(plan.end(n) >= piece.from as usize + 10, "{before:?}");
                assert!(n == 0 || plan.pieces()[n - 1].take != piece.take);
            }
            assert_eq!(plan.pieces()[0].from, 0);
        }
    }

    #[test]
    fn there_is_room_for_so_many_pieces_and_one_more_is_refused() {
        let mut plan = Plan::new(10_000, Join::over(10));
        for n in 0..31 {
            plan = plan.use_take(1, 100 + 100 * n, 150 + 100 * n).unwrap();
        }
        assert_eq!(plan.pieces().len(), 63);
        plan = plan.use_take(2, 9_000, 10_000).unwrap();
        assert_eq!(plan.pieces().len(), MOST_PIECES);
        assert!(plan.use_take(1, 9_200, 9_300).is_err());
    }

    #[test]
    fn undo_goes_back_swipe_by_swipe_and_a_drag_is_one_change() {
        let mut history = History::new(Plan::new(1_000, Join::over(10)));
        assert!(!history.undo());
        history.use_take(1, 200, 400).unwrap();
        let swiped = *history.plan();
        history.hold(1);
        for to in [210, 250, 390, 900, 300] {
            history.drag(to);
        }
        assert_eq!(list(history.plan()), [(0, 0), (300, 1), (400, 0)]);
        history.let_go();
        history.use_take(1, 300, 400).unwrap(); // changes nothing, and is no step
        assert!(history.undo());
        assert_eq!(*history.plan(), swiped);
        // A cut that comes back to where it was is no change either.
        history.hold(2);
        history.drag(500);
        history.drag(400);
        history.let_go();
        assert!(history.undo());
        assert_eq!(list(history.plan()), [(0, 0)]);
        assert!(!history.can_undo());
    }
}
