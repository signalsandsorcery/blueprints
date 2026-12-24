//! Reading a song: its manifest, its sounds, and the map of places and bridges that the director follows.

use std::sync::Arc;

use cantrips::sampler::Source;
use orrery_time::{Frame, Grid, MeterChange, TempoChange, TempoMap, Ticks};
use runepact::{SasplayManifest, StemCodec, SyncMode, ThemeManifest, TransitionKindSpec};
use scriptorium_codec::{SliceSource, decode_frames, parse_header};
use wayfinder::{
    BridgeId, BridgeSpec, MacroId, MacroTarget, SyncRule, ThemeId, ThemeSpec, TransitionEdge,
    TransitionGraph, TransitionKind,
};

/// The most places and the most layers in one place that this app plays.
pub const MOST_PLACES: usize = 8;
/// See [`MOST_PLACES`].
pub const MOST_LAYERS: usize = 8;
/// The one dial of this app: how near the wolf is.
pub const DANGER: MacroId = MacroId(0);
/// Layers with this role are silent until there is danger.
const DANGER_ROLE: &str = "danger";
/// The rate that `postExitTailFrames` is counted at.
const MANIFEST_RATE: u32 = 48_000;
/// How long a bridge rings on into the place after it, in seconds.
pub const BRIDGE_TAIL: f64 = 0.8;

/// Samples in memory: one channel or two.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    rate: u32,
    channels: Vec<Vec<f32>>,
}

impl Sound {
    /// An empty sound with room for `frames` frames, so that [`Sound::push`] never has to move it.
    pub fn with_room(rate: u32, channels: usize, frames: usize) -> Sound {
        let channel = || Vec::with_capacity(frames);
        Sound {
            rate,
            channels: (0..channels.clamp(1, 2)).map(|_| channel()).collect(),
        }
    }

    /// The sample rate it was made at.
    pub fn hertz(&self) -> u32 {
        self.rate
    }

    /// Add a piece at the end, one slice for each channel.
    pub fn push(&mut self, piece: [&[f32]; 2]) {
        for (channel, new) in self.channels.iter_mut().zip(piece) {
            channel.extend_from_slice(new);
        }
    }

    /// Read a WAV or AIFF file.
    pub fn read(bytes: &[u8]) -> Result<Sound, String> {
        let header = parse_header(&mut SliceSource(bytes)).map_err(|e| e.to_string())?;
        let rate = header.format.sample_rate.round() as u32;
        if !(8_000..=192_000).contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 192000 Hz can be played"));
        }
        let from = header.data_offset as usize;
        let size = header.frames as usize * header.format.frame_bytes();
        let samples = from.checked_add(size).and_then(|to| bytes.get(from..to));
        let samples = samples.ok_or("the file is cut off")?;
        let mut channels = vec![vec![0.0; header.frames as usize]; header.kept_channels(2)];
        let mut outs: Vec<&mut [f32]> = channels.iter_mut().map(Vec::as_mut_slice).collect();
        decode_frames(&header.format, samples, &mut outs);
        Ok(Sound { rate, channels })
    }
}

/// How the sampler reads a sound. It plays one of any rate at the right speed on a device of any rate.
impl Source for Sound {
    fn channel_count(&self) -> usize {
        self.channels.len()
    }

    fn channel(&self, index: usize) -> Option<&[f32]> {
        self.channels.get(index).map(Vec::as_slice)
    }

    fn rate(&self) -> Option<f64> {
        Some(f64::from(self.rate))
    }
}

/// One layer of a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// What it is in the music: `bed`, `tune`, `pulse`, `danger` or any other word.
    pub role: String,
    /// Its sound, by its number in [`Song::files`].
    pub file: usize,
}

impl Layer {
    /// Whether it is heard only when there is danger.
    pub fn warns(&self) -> bool {
        self.role == DANGER_ROLE
    }
}

/// A place and its music.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Its key in the manifest.
    pub name: String,
    /// Quarter notes a minute.
    pub bpm: f64,
    /// Beats in a bar, and the note that is a beat.
    pub meter: (u32, u32),
    /// Its length.
    pub length: Ticks,
    /// How long it rings on when it is left, in seconds.
    pub tail: f64,
    /// Where it may be left.
    pub sync: SyncMode,
    /// Places in it where it may be left, if `sync` asks for them.
    pub cues: Vec<Ticks>,
    /// What plays there.
    pub layers: Vec<Layer>,
}

/// A bar of music that leads into a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridge {
    /// The place it leads to. It is played in the tempo of that place.
    pub to: usize,
    /// Its length.
    pub length: Ticks,
    /// How much of it comes before the bar on which the old place is left.
    pub pickup: Ticks,
    /// Its sound, by its number in [`Song::files`].
    pub file: usize,
}

/// How to get from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    from: usize,
    to: usize,
    sync: Option<SyncMode>,
    /// The bridge, or the frames of a crossfade.
    by: Result<usize, u64>,
}

/// A song: what its manifest says.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// Its title.
    pub title: String,
    /// The places, in the order of their names.
    pub places: Vec<Place>,
    /// The bridges.
    pub bridges: Vec<Bridge>,
    /// Where it begins.
    pub first: usize,
    /// The files it needs, without the ones that several places share twice.
    pub files: Vec<String>,
    ways: Vec<Way>,
}

/// The number of a name in a list, which gets it if it does not have it.
fn number(list: &mut Vec<String>, name: &str) -> usize {
    list.iter()
        .position(|other| other == name)
        .unwrap_or_else(|| {
            list.push(name.into());
            list.len() - 1
        })
}

fn ticks(count: u64) -> Result<Ticks, String> {
    Ticks::try_from(count)
        .ok()
        .filter(|t| *t <= orrery_time::MAX_TICKS)
        .ok_or("longer than this app can count".into())
}

fn place(name: &str, theme: &ThemeManifest, files: &mut Vec<String>) -> Result<Place, String> {
    if theme.stems.len() > MOST_LAYERS {
        return Err(format!("more than {MOST_LAYERS} layers"));
    }
    let layers = theme.stems.iter().map(|stem| match stem.codec {
        StemCodec::Wav => Ok(Layer {
            role: stem.role.clone(),
            file: number(files, &stem.uri),
        }),
        other => Err(format!("{}: {other:?} files cannot be read here", stem.uri)),
    });
    Ok(Place {
        name: name.into(),
        bpm: theme.bpm,
        meter: (theme.meter.numerator, theme.meter.denominator),
        length: ticks(theme.length_ticks)?,
        tail: theme.post_exit_tail_frames as f64 / f64::from(MANIFEST_RATE),
        sync: theme.default_sync,
        cues: theme
            .exit_cues
            .iter()
            .map(|cue| ticks(*cue))
            .collect::<Result<_, _>>()?,
        layers: layers.collect::<Result<_, _>>()?,
    })
}

impl Song {
    /// Read a manifest. The error is a sentence for a person.
    pub fn parse(manifest: &str) -> Result<Song, String> {
        let manifest = SasplayManifest::parse_and_validate(manifest).map_err(|e| e.to_string())?;
        if manifest.themes.len() > MOST_PLACES {
            return Err(format!("more than {MOST_PLACES} places"));
        }
        let names: Vec<&String> = manifest.themes.keys().collect();
        // The manifest has been checked: every name in it is one of its themes.
        let known = |name: &String| names.iter().position(|n| *n == name).unwrap_or_default();
        let mut files = Vec::new();
        let mut places = Vec::new();
        for (name, theme) in &manifest.themes {
            places.push(place(name, theme, &mut files).map_err(|e| format!("{name}: {e}"))?);
        }
        let mut bridges: Vec<Bridge> = Vec::new();
        let mut ways = Vec::new();
        for way in &manifest.transitions {
            let to = known(&way.to);
            let by = match (way.kind, &way.bridge_uri, way.length_ticks) {
                (TransitionKindSpec::Bridge, Some(uri), Some(length)) => {
                    let bridge = Bridge {
                        to,
                        length: ticks(length)?,
                        pickup: ticks(way.pre_entry_ticks)?,
                        file: number(&mut files, uri),
                    };
                    // Several ways can share one bridge.
                    Ok(bridges
                        .iter()
                        .position(|b| *b == bridge)
                        .unwrap_or_else(|| {
                            bridges.push(bridge);
                            bridges.len() - 1
                        }))
                }
                _ => Err(way.crossfade_frames),
            };
            ways.push(Way {
                from: known(&way.from),
                to,
                sync: way.sync,
                by,
            });
        }
        Ok(Song {
            title: manifest.title.clone().unwrap_or_default(),
            first: known(&manifest.initial_theme),
            places,
            bridges,
            files,
            ways,
        })
    }

    /// The tempo map of a place on a device of this rate.
    pub fn tempo(&self, place: usize, rate: u32) -> Result<Arc<TempoMap>, String> {
        let place = &self.places[place];
        let (beats, note) = place.meter;
        let meter = u16::try_from(beats).ok().zip(u16::try_from(note).ok());
        let (beats, note) = meter.ok_or("a meter this app cannot count")?;
        let map = TempoMap::new(
            rate,
            &[TempoChange::from_bpm(0, place.bpm)],
            &[MeterChange::new(0, beats, note)],
        );
        map.map(Arc::new)
            .map_err(|e| format!("{}: {e}", place.name))
    }

    /// What the director needs: every place with its tempo, every bridge, every way between two places, and what the
    /// danger dial turns. `node` numbers a layer for the dial, and `air` the filter of a place.
    pub fn directions(
        &self,
        rate: u32,
        node: impl Fn(usize, usize) -> u32,
        air: impl Fn(usize) -> u32,
    ) -> Result<TransitionGraph, String> {
        let frames = |seconds: f64| (seconds * f64::from(rate)) as Frame;
        let mut themes = Vec::new();
        let mut dials = Vec::new();
        for (at, place) in self.places.iter().enumerate() {
            themes.push(ThemeSpec {
                id: ThemeId(at as u32),
                tempo_map: self.tempo(at, rate)?,
                length_ticks: place.length,
                exit_cues: place.cues.clone(),
                post_exit_tail_frames: frames(place.tail),
                default_sync: rule(place.sync),
                autonomous: None,
            });
            let dial = |target_node| MacroTarget {
                macro_id: DANGER,
                target_node,
                param_index: 0,
                min_value: 0.0,
                max_value: 1.0,
            };
            let warning = place.layers.iter().enumerate().filter(|(_, l)| l.warns());
            dials.extend(warning.map(|(layer, _)| dial(node(at, layer))));
            dials.push(dial(air(at)));
        }
        let mut bridges = Vec::new();
        for (at, bridge) in self.bridges.iter().enumerate() {
            bridges.push(BridgeSpec {
                id: BridgeId(at as u32),
                tempo_map: self.tempo(bridge.to, rate)?,
                length_ticks: bridge.length,
                pre_entry_ticks: bridge.pickup,
                post_exit_tail_frames: frames(BRIDGE_TAIL),
            });
        }
        let ways = self.ways.iter().map(|way| TransitionEdge {
            from: ThemeId(way.from as u32),
            to: ThemeId(way.to as u32),
            sync: way.sync.map(rule),
            kind: match way.by {
                Ok(bridge) => TransitionKind::Bridge(BridgeId(bridge as u32)),
                Err(crossfade_frames) => TransitionKind::Crossfade { crossfade_frames },
            },
        });
        TransitionGraph::new(
            ThemeId(self.first as u32),
            themes,
            bridges,
            ways.collect(),
            dials,
        )
        .map_err(|e| e.to_string())
    }
}

/// The manifest's word for where a place may be left, as the director's.
fn rule(sync: SyncMode) -> SyncRule {
    match sync {
        SyncMode::Immediate => SyncRule::Immediate,
        SyncMode::Beat => SyncRule::Grid(Grid::Beat),
        SyncMode::Bar => SyncRule::Grid(Grid::Bar),
        SyncMode::ThemeEnd => SyncRule::ThemeEnd,
        SyncMode::NextCue => SyncRule::NextCue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music;

    #[test]
    fn the_songs_own_manifest_is_understood() {
        let song = Song::parse(music::MANIFEST).unwrap();
        let names: Vec<&str> = song.places.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["camp", "forest", "keep", "ravine"]);
        assert_eq!((song.files.len(), song.bridges.len()), (20, 4));
        assert_eq!(song.places[2].meter, (7, 8));
        assert!(song.places.iter().all(|p| p.layers[3].warns()));
        for name in &song.files {
            let made = name.strip_suffix(".wav").and_then(music::part);
            assert!(made.is_some(), "{name} is not made");
        }
    }

    #[test]
    fn every_place_and_bridge_is_as_long_as_its_sound() {
        let song = Song::parse(music::MANIFEST).unwrap();
        let sound = |file: usize| {
            let name = song.files[file].strip_suffix(".wav").unwrap();
            music::part(name).unwrap()[0].len()
        };
        for (at, place) in song.places.iter().enumerate() {
            let body = song.tempo(at, 48_000).unwrap().frame_at(place.length) as usize;
            let tail = (place.tail * 48_000.0) as usize;
            for layer in &place.layers {
                assert!(sound(layer.file).abs_diff(body + tail) <= 1, "{layer:?}");
            }
        }
        for bridge in &song.bridges {
            let body = song
                .tempo(bridge.to, 48_000)
                .unwrap()
                .frame_at(bridge.length);
            assert!(sound(bridge.file) >= body as usize + 38_400, "{bridge:?}");
        }
    }

    #[test]
    fn what_cannot_be_played_is_refused_with_a_reason() {
        let other = music::MANIFEST.replacen("\"codec\": \"wav\"", "\"codec\": \"flac\"", 1);
        let error = Song::parse(&other).unwrap_err();
        assert_eq!(error, "camp: camp-bed.wav: Flac files cannot be read here");
        let error = Song::parse("{").unwrap_err();
        assert!(error.starts_with("json error"), "{error}");
        assert!(Sound::read(b"no sound").is_err());
    }
}
