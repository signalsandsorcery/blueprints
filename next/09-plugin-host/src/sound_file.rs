//! A saved sound as a file: which plug-in it is from, then the bytes Summoner gave.
//!
//! Summoner's bytes do not name their plug-in, and some plug-ins take a stranger's sound without a word. So three lines of
//! text stand before them: what this file is, the plug-in's own number, and its name.

use summoner_proto::plugin::PluginRef;

const FIRST_LINE: &str = "plugin-host sound 1";

/// The number a plug-in keeps for life: a VST3 class id, or an Audio Unit's codes.
fn number(plugin: &PluginRef) -> &str {
    plugin
        .class_id()
        .or(plugin.au_codes())
        .unwrap_or("a plug-in of the self-test")
}

/// The file for this sound of this plug-in.
pub fn pack(plugin: &PluginRef, sound: &[u8]) -> Vec<u8> {
    // A name with a line break would end its line too early.
    let name = plugin.name().replace(['\r', '\n'], " ");
    let head = format!("{FIRST_LINE}\n{}\n{name}\n", number(plugin));
    [head.as_bytes(), sound].concat()
}

/// The sound in a file, if it is one of this plug-in's; otherwise a sentence that says what it is.
pub fn unpack<'a>(plugin: &PluginRef, file: &'a [u8]) -> Result<&'a [u8], String> {
    let mut parts = file.splitn(4, |b| *b == b'\n');
    let (first, id, name, sound) = (parts.next(), parts.next(), parts.next(), parts.next());
    let (Some(id), Some(name), Some(sound), true) =
        (id, name, sound, first == Some(FIRST_LINE.as_bytes()))
    else {
        return Err("This file is not a sound saved here.".into());
    };
    if id != number(plugin).as_bytes() {
        return Err(format!(
            "This is a sound of another plug-in, {}.",
            String::from_utf8_lossy(name)
        ));
    }
    Ok(sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(id: char, name: &str) -> PluginRef {
        let path = std::env::temp_dir().join("a.vst3");
        PluginRef::vst3(path, id.to_string().repeat(32), name).unwrap()
    }

    #[test]
    fn a_sound_goes_only_to_the_plug_in_it_is_from() {
        // The bytes may hold line breaks and zeros.
        let sound = b"\n\0one\ntwo\n";
        let file = pack(&plugin('a', "Organ\nTwo"), sound);
        assert_eq!(unpack(&plugin('a', "renamed"), &file), Ok(&sound[..]));
        let refused = unpack(&plugin('b', "Organ"), &file).unwrap_err();
        assert_eq!(refused, "This is a sound of another plug-in, Organ Two.");
    }

    #[test]
    fn any_other_file_is_refused() {
        let good = pack(&plugin('a', "Organ"), b"");
        assert_eq!(unpack(&plugin('a', "Organ"), &good), Ok(&b""[..]));
        for file in [&b""[..], b"RIFF....", &good[..good.len() - 1], &good[1..]] {
            assert!(unpack(&plugin('a', "Organ"), file).is_err());
        }
    }
}
