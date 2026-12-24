//! The map: four places, someone who walks, and a wolf.
//!
//! This is the game, and it knows nothing of sound. It answers two questions, many times a second: whose music should
//! play, and how near is the wolf. A game of your own would answer them in its own way, and the rest could stay.

/// A point on the map, which is 100 wide and 75 high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// From left to right.
    pub x: f64,
    /// From top to bottom.
    pub y: f64,
}

/// The size of the map.
pub const SIZE: Point = Point { x: 100.0, y: 75.0 };

/// A place on the map: a circle. Its music is the one with the same name in the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    /// The song's name for it.
    pub name: &'static str,
    /// Its middle.
    pub at: Point,
    /// Its size.
    pub radius: f64,
}

/// The places.
pub const SITES: [Site; 4] = [
    Site {
        name: "camp",
        at: Point { x: 20.0, y: 57.0 },
        radius: 13.0,
    },
    Site {
        name: "forest",
        at: Point { x: 28.0, y: 20.0 },
        radius: 15.0,
    },
    Site {
        name: "ravine",
        at: Point { x: 74.0, y: 19.0 },
        radius: 14.0,
    },
    Site {
        name: "keep",
        at: Point { x: 80.0, y: 56.0 },
        radius: 14.0,
    },
];

/// Where the wolf sleeps.
pub const LAIR: Point = Point { x: 50.0, y: 40.0 };

/// Steps a second, on the map's scale.
const WALK: f64 = 15.0;
/// The wolf is slower, so one can get away.
const PROWL: f64 = 10.0;
/// The wolf stops this near.
const NEAR: f64 = 6.0;
/// From here on it is not felt at all.
const FAR: f64 = 30.0;

impl Point {
    fn to(self, other: Point) -> f64 {
        let (x, y) = (other.x - self.x, other.y - self.y);
        (x * x + y * y).sqrt()
    }

    /// Go towards a point, by at most `step`.
    fn toward(self, goal: Point, step: f64) -> Point {
        let far = self.to(goal);
        if far <= step {
            return goal;
        }
        let part = step / far;
        Point {
            x: self.x + (goal.x - self.x) * part,
            y: self.y + (goal.y - self.y) * part,
        }
    }

    fn on_the_map(self) -> Point {
        let inside = |x: f64, most: f64| {
            if x.is_finite() {
                x.clamp(0.0, most)
            } else {
                most / 2.0
            }
        };
        Point {
            x: inside(self.x, SIZE.x),
            y: inside(self.y, SIZE.y),
        }
    }
}

/// Everything that moves.
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    /// Where the walker is.
    pub walker: Point,
    /// Where the walker is going.
    pub goal: Point,
    /// Where the wolf is.
    pub wolf: Point,
    /// Whether the wolf is awake. Then it follows the walker; else it goes home.
    pub awake: bool,
    /// The place whose music should play, by its number in [`SITES`].
    pub place: usize,
}

impl Default for World {
    fn default() -> Self {
        World {
            walker: SITES[0].at,
            goal: SITES[0].at,
            wolf: LAIR,
            awake: false,
            place: 0,
        }
    }
}

impl World {
    /// Walk to a point.
    pub fn walk_to(&mut self, goal: Point) {
        self.goal = goal.on_the_map();
    }

    /// Let some time pass, in seconds.
    pub fn pass(&mut self, seconds: f64) {
        self.walker = self.walker.toward(self.goal, WALK * seconds);
        let (goal, keep) = if self.awake {
            (self.walker, NEAR)
        } else {
            (LAIR, 0.0)
        };
        let step = (self.wolf.to(goal) - keep).clamp(0.0, PROWL * seconds);
        self.wolf = self.wolf.toward(goal, step);
        // On the way between two places nothing changes: the music of the last one goes along. So somebody who walks up
        // and down on an edge does not make it flutter.
        let inside = |site: &Site| site.at.to(self.walker) < site.radius;
        if let Some(place) = SITES.iter().position(inside) {
            self.place = place;
        }
    }

    /// How near the wolf is: 0 for far away or asleep at home, 1 for right behind you.
    pub fn danger(&self) -> f32 {
        // A sleeping wolf is no danger, however near one walks. One that goes home is less and less.
        let home = self.wolf.to(LAIR);
        let awake = if self.awake {
            1.0
        } else {
            (home / FAR).min(1.0)
        };
        let near = (FAR - self.wolf.to(self.walker)) / (FAR - NEAR);
        (near.clamp(0.0, 1.0) * awake) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(world: &mut World, seconds: f64) {
        for _ in 0..(seconds * 60.0) as usize {
            world.pass(1.0 / 60.0);
        }
    }

    #[test]
    fn the_places_do_not_touch_and_lie_on_the_map() {
        for (n, one) in SITES.iter().enumerate() {
            for other in &SITES[n + 1..] {
                assert!(
                    one.at.to(other.at) > one.radius + other.radius,
                    "{}",
                    one.name
                );
            }
            assert!(one.at.x - one.radius > 0.0 && one.at.x + one.radius < SIZE.x);
            assert!(one.at.y - one.radius > 0.0 && one.at.y + one.radius < SIZE.y);
        }
    }

    #[test]
    fn the_music_changes_on_arrival_and_not_on_the_way() {
        let mut world = World::default();
        world.walk_to(SITES[3].at);
        wait(&mut world, 1.5);
        assert!(SITES[0].at.to(world.walker) > SITES[0].radius);
        assert_eq!(world.place, 0);
        wait(&mut world, 3.0);
        assert_eq!((world.place, world.walker), (3, SITES[3].at));
    }

    #[test]
    fn danger_follows_the_wolf() {
        let mut world = World::default();
        world.walk_to(LAIR);
        wait(&mut world, 3.0);
        assert_eq!(world.danger(), 0.0, "asleep");
        world.awake = true;
        world.walk_to(SITES[2].at);
        wait(&mut world, 10.0);
        assert!(world.danger() > 0.99, "{}", world.danger());
        world.awake = false;
        world.walk_to(SITES[0].at);
        wait(&mut world, 12.0);
        assert_eq!((world.danger(), world.wolf), (0.0, LAIR));
    }

    #[test]
    fn a_goal_that_is_no_place_at_all_is_on_the_map() {
        let mut world = World::default();
        for (x, y) in [(-5.0, 900.0), (f64::NAN, f64::INFINITY)] {
            world.walk_to(Point { x, y });
            let Point { x, y } = world.goal;
            assert!((0.0..=SIZE.x).contains(&x) && (0.0..=SIZE.y).contains(&y));
        }
    }
}
