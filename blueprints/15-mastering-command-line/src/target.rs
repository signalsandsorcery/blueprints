//! How loud a song is to be, and how high its peaks may go. The numbers are in a text file that a person can change.

/// The targets that come with the app, in the form that [`parse`] reads.
pub const BUILT_IN: &str = "\
# name      loudness (LUFS)   highest true peak (dBTP)
soft        -23               -1
even        -16               -1
strong      -14               -1
dense       -10               -1

# The names say how it sounds, not where it goes. A service that takes your songs says on its own page which loudness it
# wants and what it does with other songs. Put its numbers here, or give them with --loudness and --peak.
";

/// The name of the target that is used if none is chosen.
pub const FIRST_CHOICE: &str = "strong";

/// What a song is brought to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Integrated loudness in LUFS.
    pub loudness: f32,
    /// The highest true peak in dBTP.
    pub peak: f32,
}

impl Target {
    /// A target, if the numbers make sense. The error is a sentence for a person.
    pub fn new(loudness: f32, peak: f32) -> Result<Target, String> {
        if !(-40.0..=-5.0).contains(&loudness) {
            return Err(format!("a loudness of {loudness} LUFS: -40 to -5"));
        }
        // The limiter's ceiling goes down to -24 dB, and has to go a little below the peak.
        if !(-20.0..=0.0).contains(&peak) {
            return Err(format!("a peak of {peak} dBTP: -20 to 0"));
        }
        Ok(Target { loudness, peak })
    }
}

/// Read a list of targets: a name, a loudness and a peak on each line. `#` begins a remark.
pub fn parse(text: &str) -> Result<Vec<(String, Target)>, String> {
    let mut targets: Vec<(String, Target)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = line.split_whitespace().collect();
        let wrong = |why: &str| format!("line {}: {why}", n + 1);
        let (name, numbers) = match words[..] {
            [] => continue,
            [name, loudness, peak] => (name, [loudness, peak]),
            _ => return Err(wrong("a name, a loudness and a peak")),
        };
        let [loudness, peak] = numbers.map(|word| word.parse::<f32>());
        let (Ok(loudness), Ok(peak)) = (loudness, peak) else {
            return Err(wrong("the loudness and the peak are numbers"));
        };
        if targets.iter().any(|(other, _)| other == name) {
            return Err(wrong(&format!("{name} is there twice")));
        }
        let target = Target::new(loudness, peak).map_err(|e| wrong(&e))?;
        targets.push((name.into(), target));
    }
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_targets_can_be_read_and_the_first_choice_is_one() {
        let targets = parse(BUILT_IN).unwrap();
        assert_eq!(targets.len(), 4);
        assert!(targets.iter().any(|(name, _)| name == FIRST_CHOICE));
    }

    #[test]
    fn a_wrong_line_is_named() {
        for (text, why) in [
            ("a -14", "line 1: a name, a loudness and a peak"),
            ("\na -14 x", "line 2: the loudness and the peak are numbers"),
            ("a -14 NaN", "line 1: a peak of NaN dBTP: -20 to 0"),
            ("a 14 -1", "line 1: a loudness of 14 LUFS: -40 to -5"),
            ("a -14 -1\na -9 -1", "line 2: a is there twice"),
        ] {
            assert_eq!(parse(text), Err(why.into()));
        }
    }
}
