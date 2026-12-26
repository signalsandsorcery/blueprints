//! What stands in the bay: modules with their knobs, and the cables between them. Plain data and no sound.
//!
//! Every change is checked here first, so that a refusal has words a person can use, and nothing has changed after it.
//! The same words are the terminal's commands and the lines of a saved patch:
//!
//! ```text
//! osc1 pitch=110 shape=saw beat=8
//! osc1 > filter1
//! filter1 > out
//! ```

use std::fmt;

/// The most modules in a bay, with the way out.
pub const MOST_MODULES: usize = 32;
/// The most cables.
pub const MOST_CABLES: usize = 128;

/// A setting of a module.
#[derive(Debug)]
pub struct Knob {
    /// What it is called in a command.
    pub id: &'static str,
    /// Its unit, or nothing.
    pub unit: &'static str,
    /// The smallest value.
    pub min: f64,
    /// The largest value.
    pub max: f64,
    /// The value of a new module.
    pub start: f64,
    /// Whether equal ways on a knob are equal factors, as for a frequency.
    pub factors: bool,
    /// The names of its values 0, 1, 2 and so on, if it is a choice.
    pub choices: &'static [&'static str],
}

const fn knob(id: &'static str, unit: &'static str, min: f64, max: f64, start: f64) -> Knob {
    Knob {
        id,
        unit,
        min,
        max,
        start,
        factors: false,
        choices: &[],
    }
}

const fn factors(knob: Knob) -> Knob {
    Knob {
        factors: true,
        ..knob
    }
}

const fn choice(id: &'static str, choices: &'static [&'static str], start: f64) -> Knob {
    Knob {
        choices,
        ..knob(id, "", 0.0, choices.len() as f64 - 1.0, start)
    }
}

/// What kind of module it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Makes a tone. It has no input.
    Osc,
    /// Takes a part of a sound away.
    Filter,
    /// Repeats a sound, quieter each time.
    Echo,
    /// The way out, to the loudspeakers. There is one, and it is always there.
    Out,
}

impl Kind {
    /// The kinds that can be added.
    pub const ADDED: [Kind; 3] = [Kind::Osc, Kind::Filter, Kind::Echo];

    /// What it is called in a command.
    pub const fn id(self) -> &'static str {
        match self {
            Kind::Osc => "osc",
            Kind::Filter => "filter",
            Kind::Echo => "echo",
            Kind::Out => "out",
        }
    }

    /// Its knobs. A knob's place here is its number.
    pub const fn knobs(self) -> &'static [Knob] {
        const OSC: [Knob; 5] = [
            factors(knob("pitch", "Hz", 20.0, 5_000.0, 110.0)),
            choice("shape", &["sine", "triangle", "saw", "pulse"], 2.0),
            knob("level", "", 0.0, 1.0, 0.25),
            knob("beat", "hits a bar", 0.0, 32.0, 0.0),
            knob("pan", "", -1.0, 1.0, 0.0),
        ];
        const FILTER: [Knob; 3] = [
            factors(knob("cutoff", "Hz", 20.0, 20_000.0, 800.0)),
            factors(knob("resonance", "", 0.5, 20.0, 1.0)),
            choice("kind", &["low", "band", "high"], 0.0),
        ];
        const ECHO: [Knob; 3] = [
            knob("time", "s", 0.02, 2.0, 0.375),
            knob("feedback", "", 0.0, 0.95, 0.45),
            knob("mix", "", 0.0, 1.0, 0.4),
        ];
        const OUT: [Knob; 1] = [knob("level", "", 0.0, 1.0, 0.8)];
        match self {
            Kind::Osc => &OSC,
            Kind::Filter => &FILTER,
            Kind::Echo => &ECHO,
            Kind::Out => &OUT,
        }
    }

    /// Whether a cable can go into it.
    pub const fn has_input(self) -> bool {
        !matches!(self, Kind::Osc)
    }

    /// Whether a cable can come out of it.
    pub const fn has_output(self) -> bool {
        !matches!(self, Kind::Out)
    }
}

/// A module's identity. It is never given to another module, also not after this one is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

/// The way out's identity.
pub const OUT: Id = Id(0);

/// A module in the bay.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// Its identity.
    pub id: Id,
    /// What it is.
    pub kind: Kind,
    /// Which one of its kind, from 1.
    pub number: u32,
    /// The value of each knob of [`Kind::knobs`].
    pub values: Vec<f64>,
}

impl Module {
    fn new(id: Id, kind: Kind, number: u32) -> Module {
        Module {
            id,
            kind,
            number,
            values: kind.knobs().iter().map(|knob| knob.start).collect(),
        }
    }

    /// What it is called: `osc1`, `filter2`, `out`.
    pub fn name(&self) -> String {
        match self.kind {
            Kind::Out => "out".into(),
            kind => format!("{}{}", kind.id(), self.number),
        }
    }
}

/// Why a change was refused. Nothing has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There is no module of this name.
    NoModule(String),
    /// There is no kind of module of this name.
    NoKind(String),
    /// The module has no such knob.
    NoKnob(String, String),
    /// The knob does not have this value.
    NoValue(String),
    /// The cable would lead a sound back into itself. The way round, by name: the first is also the last.
    Circle(Vec<String>),
    /// This cable is there already.
    Twice(String, String),
    /// There is no such cable.
    NoCable(String, String),
    /// No cable goes into this module.
    NoInput(String),
    /// No cable comes out of this module.
    NoOutput(String),
    /// The way out stays.
    OutStays,
    /// The bay has all the modules it can hold.
    ManyModules,
    /// The bay has all the cables it can hold.
    ManyCables,
    /// This is no command.
    NoCommand(String),
}

/// A word as it was written, for a sentence: only its beginning if it is long, and nothing in it that moves a terminal's
/// cursor or changes its colours. A patch may come from a stranger.
fn shown(word: &str) -> String {
    const LETTERS: usize = 40;
    let start: String = word.chars().take(LETTERS).collect();
    let more = if start.len() < word.len() { "…" } else { "" };
    let start = start.replace(char::is_control, "\u{fffd}");
    format!("{start}{more}")
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::NoModule(name) => write!(f, "there is no {} in the bay", shown(name)),
            Refused::NoKind(name) => {
                let name = shown(name);
                write!(f, "there is no module \"{name}\": osc, filter or echo")
            }
            Refused::NoKnob(module, knob) => {
                write!(f, "{module} has no knob \"{}\"", shown(knob))
            }
            Refused::NoValue(why) => f.write_str(why),
            Refused::Circle(way) => {
                write!(
                    f,
                    "that would lead the sound in a circle: {}",
                    way.join(" > ")
                )?;
                f.write_str(". For a sound that comes back, turn up an echo's feedback")
            }
            Refused::Twice(from, to) => write!(f, "{from} > {to} is there already"),
            Refused::NoCable(from, to) => write!(f, "there is no cable from {from} to {to}"),
            Refused::NoInput(name) => write!(f, "{name} makes its own sound and has no input"),
            Refused::NoOutput(name) => write!(f, "{name} leads to the loudspeakers and no further"),
            Refused::OutStays => f.write_str("the way out stays"),
            Refused::ManyModules => write!(f, "the bay is full: {MOST_MODULES} modules"),
            Refused::ManyCables => write!(f, "the bay is full: {MOST_CABLES} cables"),
            Refused::NoCommand(line) => {
                write!(f, "\"{}\" is no command; try help", shown(line))
            }
        }
    }
}

impl std::error::Error for Refused {}

/// Modules and cables.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    modules: Vec<Module>,
    cables: Vec<(Id, Id)>,
    next: u64,
}

impl Default for Patch {
    fn default() -> Patch {
        Patch::new()
    }
}

/// The modules on a way along these cables from one to another, both included.
pub fn way(cables: &[(Id, Id)], from: Id, to: Id) -> Option<Vec<Id>> {
    // Each module that was reached, and the one before it.
    let mut reached = vec![(from, from)];
    let mut at = 0;
    while let Some(&(here, _)) = reached.get(at) {
        if here == to {
            let mut way = vec![here];
            while let Some(&last) = way.last()
                && last != from
            {
                way.extend(reached.iter().find(|(id, _)| *id == last).map(|r| r.1));
            }
            way.reverse();
            return Some(way);
        }
        for (a, b) in cables {
            if *a == here && !reached.iter().any(|(id, _)| id == b) {
                reached.push((*b, here));
            }
        }
        at += 1;
    }
    None
}

impl Patch {
    /// The way out alone.
    pub fn new() -> Patch {
        Patch {
            modules: vec![Module::new(OUT, Kind::Out, 1)],
            cables: Vec::new(),
            next: 1,
        }
    }

    /// The modules, the way out first.
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// The cables, each from a module to a module.
    pub fn cables(&self) -> &[(Id, Id)] {
        &self.cables
    }

    /// A module by its identity.
    pub fn get(&self, id: Id) -> Option<&Module> {
        self.modules.iter().find(|module| module.id == id)
    }

    /// A module by its name.
    pub fn find(&self, name: &str) -> Result<Id, Refused> {
        let found = self.modules.iter().find(|module| module.name() == name);
        found
            .map(|module| module.id)
            .ok_or_else(|| Refused::NoModule(name.into()))
    }

    fn known(&self, id: Id) -> Result<&Module, Refused> {
        self.get(id)
            .ok_or_else(|| Refused::NoModule(format!("module {}", id.0)))
    }

    /// Adds a module that is joined to nothing. It gets the first number that is free.
    pub fn add(&mut self, kind: Kind) -> Result<Id, Refused> {
        let taken = |n: &u32| {
            self.modules
                .iter()
                .any(|m| m.kind == kind && m.number == *n)
        };
        let number = (1..).find(|n| !taken(n)).unwrap_or(1);
        self.add_numbered(kind, number)
    }

    fn add_numbered(&mut self, kind: Kind, number: u32) -> Result<Id, Refused> {
        if kind == Kind::Out {
            return Err(Refused::NoKind("out".into()));
        }
        if self.modules.len() >= MOST_MODULES {
            return Err(Refused::ManyModules);
        }
        let id = Id(self.next);
        self.next += 1;
        self.modules.push(Module::new(id, kind, number));
        Ok(id)
    }

    /// Takes a module away, with its cables.
    pub fn remove(&mut self, id: Id) -> Result<(), Refused> {
        self.known(id)?;
        if id == OUT {
            return Err(Refused::OutStays);
        }
        self.modules.retain(|module| module.id != id);
        self.cables.retain(|(from, to)| *from != id && *to != id);
        Ok(())
    }

    /// Whether this cable could be put in now. A page asks it before a cable is let go.
    pub fn allows(&self, from: Id, to: Id) -> Result<(), Refused> {
        let (a, b) = (self.known(from)?, self.known(to)?);
        if !a.kind.has_output() {
            return Err(Refused::NoOutput(a.name()));
        }
        if !b.kind.has_input() {
            return Err(Refused::NoInput(b.name()));
        }
        if self.cables.contains(&(from, to)) {
            return Err(Refused::Twice(a.name(), b.name()));
        }
        if let Some(way) = way(&self.cables, to, from) {
            // The way back, closed by the new cable.
            let names = way.iter().chain([&to]);
            return Err(Refused::Circle(
                names.filter_map(|id| Some(self.get(*id)?.name())).collect(),
            ));
        }
        if self.cables.len() >= MOST_CABLES {
            return Err(Refused::ManyCables);
        }
        Ok(())
    }

    /// Puts a cable in.
    pub fn connect(&mut self, from: Id, to: Id) -> Result<(), Refused> {
        self.allows(from, to)?;
        self.cables.push((from, to));
        Ok(())
    }

    /// Takes a cable away.
    pub fn disconnect(&mut self, from: Id, to: Id) -> Result<(), Refused> {
        let (a, b) = (self.known(from)?.name(), self.known(to)?.name());
        let place = self.cables.iter().position(|cable| *cable == (from, to));
        self.cables.remove(place.ok_or(Refused::NoCable(a, b))?);
        Ok(())
    }

    /// Turns a knob, by its number in [`Kind::knobs`].
    pub fn set(&mut self, id: Id, knob: usize, value: f64) -> Result<(), Refused> {
        let module = self.known(id)?;
        let name = module.name();
        let Some(rule) = module.kind.knobs().get(knob) else {
            return Err(Refused::NoKnob(name, knob.to_string()));
        };
        let whole = !rule.choices.is_empty() || rule.id == "beat";
        if !(rule.min..=rule.max).contains(&value) || (whole && value.fract() != 0.0) {
            return Err(Refused::NoValue(match rule.choices {
                [] => format!(
                    "{name}'s {} goes from {} to {}{}{}",
                    rule.id,
                    rule.min,
                    rule.max,
                    if rule.unit.is_empty() { "" } else { " " },
                    rule.unit
                ),
                names => format!("{name}'s {} is {}", rule.id, names.join(", ")),
            }));
        }
        for module in &mut self.modules {
            if module.id == id {
                module.values[knob] = value;
            }
        }
        Ok(())
    }

    /// Turns a knob by the names of both, to a number or the name of a choice.
    fn set_by_name(&mut self, module: &str, knob: &str, value: &str) -> Result<(), Refused> {
        let id = self.find(module)?;
        let knobs = self.known(id)?.kind.knobs();
        let place = knobs.iter().position(|rule| rule.id == knob);
        let place = place.ok_or_else(|| Refused::NoKnob(module.into(), knob.into()))?;
        let named = knobs[place].choices.iter().position(|name| *name == value);
        // What is no number is out of every range, and gets the words for that.
        let number = named.map_or_else(|| value.parse().unwrap_or(f64::NAN), |n| n as f64);
        self.set(id, place, number)
    }

    /// Does what a line says, one of:
    ///
    /// ```text
    /// add echo            osc1 > filter1        osc1 pitch=220 shape=sine
    /// remove echo1        osc1 x filter1
    /// ```
    pub fn tell(&mut self, line: &str) -> Result<(), Refused> {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[..] {
            ["add", kind] => {
                let kind = Kind::ADDED.into_iter().find(|k| k.id() == kind);
                self.add(kind.ok_or_else(|| Refused::NoKind(words[1].into()))?)
                    .map(|_| ())
            }
            ["remove", name] => self.remove(self.find(name)?),
            [from, ">", to] => self.connect(self.find(from)?, self.find(to)?),
            [from, "x", to] => self.disconnect(self.find(from)?, self.find(to)?),
            [name, _, ..] if words[1..].iter().all(|word| word.contains('=')) => {
                // All of the line or nothing.
                let mut changed = self.clone();
                for word in &words[1..] {
                    let (knob, value) = word.split_once('=').unwrap_or((word, ""));
                    changed.set_by_name(name, knob, value)?;
                }
                *self = changed;
                Ok(())
            }
            _ => Err(Refused::NoCommand(line.trim().into())),
        }
    }

    /// The patch as lines: a line for each module with its knobs, then a line for each cable.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for module in &self.modules {
            text += &module.name();
            for (knob, value) in module.kind.knobs().iter().zip(&module.values) {
                match knob.choices.get(*value as usize) {
                    Some(name) => text += &format!(" {}={name}", knob.id),
                    None => text += &format!(" {}={value}", knob.id),
                }
            }
            text.push('\n');
        }
        let name = |id: &Id| self.get(*id).map(Module::name).unwrap_or_default();
        for (from, to) in &self.cables {
            text += &format!("{} > {}\n", name(from), name(to));
        }
        text
    }

    /// Reads what [`Patch::to_text`] wrote. A module that a line names for the first time is added. Empty lines and
    /// lines that begin with `#` say nothing.
    pub fn from_text(text: &str) -> Result<Patch, String> {
        let mut patch = Patch::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let name = line.split_whitespace().next().unwrap_or_default();
            let done = match Patch::named(name) {
                Some((kind, number)) if patch.find(name).is_err() && !line.contains('>') => {
                    patch.add_numbered(kind, number).map(|_| ())
                }
                _ => Ok(()),
            };
            done.and_then(|()| {
                if line == name {
                    patch.find(name).map(|_| ())
                } else {
                    patch.tell(line)
                }
            })
            .map_err(|why| format!("line {}: {why}", n + 1))?;
        }
        Ok(patch)
    }

    /// The kind and the number in a name such as `osc12`.
    fn named(name: &str) -> Option<(Kind, u32)> {
        Kind::ADDED.into_iter().find_map(|kind| {
            let number = name.strip_prefix(kind.id())?;
            let plain = number.bytes().all(|b| b.is_ascii_digit()) && !number.starts_with('0');
            Some((kind, number.parse().ok().filter(|_| plain)?))
        })
    }

    /// The same patch, with the identity of every module that `other` has too, by name. What stays keeps sounding when
    /// this patch takes the other's place.
    pub fn in_place_of(mut self, other: &Patch) -> Patch {
        let mut next = self.next.max(other.next);
        let mut new = Vec::new();
        for module in &mut self.modules {
            let old = module.id;
            let same = other.modules.iter().find(|m| m.name() == module.name());
            module.id = same.map_or_else(
                || {
                    next += 1;
                    Id(next - 1)
                },
                |m| m.id,
            );
            new.push((old, module.id));
        }
        let now = |id: Id| new.iter().find(|(old, _)| *old == id).map_or(id, |n| n.1);
        for cable in &mut self.cables {
            *cable = (now(cable.0), now(cable.1));
        }
        self.next = next;
        self
    }
}

/// A patch to begin with: a bass and a bell in one bar, through a filter and an echo.
pub const DEMO: &str = "\
osc1 pitch=55 shape=saw level=0.35 beat=8
osc2 pitch=440 shape=sine level=0.16 beat=3 pan=0.4
filter1 cutoff=700 resonance=5
echo1 time=0.375 feedback=0.55 mix=0.5
osc1 > filter1
filter1 > out
osc2 > echo1
echo1 > out
";

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Patch {
        Patch::from_text(DEMO).unwrap()
    }

    fn refusal(line: &str) -> String {
        let (before, mut patch) = (demo(), demo());
        let why = patch.tell(line).unwrap_err().to_string();
        assert_eq!(patch, before, "{line}: nothing has changed");
        why
    }

    #[test]
    fn a_refusal_names_what_is_wrong() {
        for (line, words) in [
            (
                "filter1 > filter1",
                "that would lead the sound in a circle: filter1 > filter1. For",
            ),
            ("osc1 > filter1", "osc1 > filter1 is there already"),
            ("osc1 x echo1", "there is no cable from osc1 to echo1"),
            ("echo1 > osc1", "osc1 makes its own sound and has no input"),
            (
                "out > echo1",
                "out leads to the loudspeakers and no further",
            ),
            ("osc9 > out", "there is no osc9 in the bay"),
            (
                "add drum",
                "there is no module \"drum\": osc, filter or echo",
            ),
            ("add out", "there is no module \"out\""),
            ("remove out", "the way out stays"),
            ("osc1 colour=3", "osc1 has no knob \"colour\""),
            ("osc1 pitch=5", "osc1's pitch goes from 20 to 5000 Hz"),
            ("osc1 pitch=nan", "osc1's pitch goes"),
            ("osc1 pitch=220 beat=1.5", "osc1's beat goes from 0 to 32"),
            (
                "osc1 shape=round",
                "osc1's shape is sine, triangle, saw, pulse",
            ),
            ("dance", "\"dance\" is no command"),
        ] {
            let why = refusal(line);
            assert!(why.starts_with(words), "{line}: {why}");
        }
    }

    #[test]
    fn a_circle_is_shown_the_whole_way_round() {
        let mut patch = demo();
        for line in ["add echo", "filter1 > echo1", "echo1 > echo2"] {
            patch.tell(line).unwrap();
        }
        let why = patch.tell("echo2 > filter1").unwrap_err();
        let way = ["filter1", "echo1", "echo2", "filter1"].map(String::from);
        assert_eq!(why, Refused::Circle(way.into()));
    }

    #[test]
    fn a_full_bay_says_so() {
        let mut patch = Patch::new();
        for n in 1..MOST_MODULES {
            patch
                .add(if n < 8 { Kind::Osc } else { Kind::Echo })
                .unwrap();
        }
        assert_eq!(patch.add(Kind::Osc), Err(Refused::ManyModules));
        let ids: Vec<(Id, Kind)> = patch.modules().iter().map(|m| (m.id, m.kind)).collect();
        let pairs = ids.iter().flat_map(|a| ids.iter().map(move |b| (*a, *b)));
        let forward = pairs.filter(|((a, _), (b, kind))| b > a && *kind == Kind::Echo && a.0 > 0);
        let refused = forward
            .filter_map(|((a, _), (b, _))| patch.connect(a, b).err())
            .next();
        assert_eq!(refused, Some(Refused::ManyCables));
        assert_eq!(patch.cables().len(), MOST_CABLES);
    }

    #[test]
    fn a_patch_comes_back_from_its_text() {
        let mut patch = demo();
        for line in [
            "add osc",
            "remove osc1",
            "osc3 pitch=61.735 shape=pulse",
            "osc3 > out",
        ] {
            patch.tell(line).unwrap();
        }
        let back = Patch::from_text(&patch.to_text()).unwrap();
        assert_eq!(back.to_text(), patch.to_text());
        // Under the identities of the patch it takes the place of.
        assert_eq!(back.in_place_of(&patch).modules(), patch.modules());
        for (text, words) in [
            (
                "osc1\nosc1 > out\nosc1 > out",
                "line 3: osc1 > out is there",
            ),
            ("echo1 > out", "line 1: there is no echo1"),
            ("osc0", "line 1: "),
            (
                "\x1b[2J\x07 pitch=1",
                "line 1: there is no \u{fffd}[2J\u{fffd} in the bay",
            ),
            (
                &"x".repeat(1 << 20),
                "line 1: there is no xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx… in the bay",
            ),
        ] {
            let why = Patch::from_text(text).words();
            assert!(why.starts_with(words), "{text}: {why}");
        }
    }

    trait Words {
        fn words(self) -> String;
    }
    impl Words for Result<Patch, String> {
        fn words(self) -> String {
            self.map_or_else(|why| why, |patch| format!("read: {patch:?}"))
        }
    }
}
