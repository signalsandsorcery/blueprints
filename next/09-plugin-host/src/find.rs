//! What is in a plug-in file. Loading a stranger's code is the risky moment, so `summoner-scan` does it in a process of
//! its own with a time limit, and this program only reads the answer.

use std::ffi::OsString;
use std::path::Path;

use summoner_proto::codec::{Scan, ScanFormat, ScanVerdict};
use summoner_proto::plugin::{PluginRef, ScanClass};
use summoner_scan::scan::{Pedal, ScanConfig, ScanEnd, ScanReport, ScanSupervisor};

/// A plug-in that can be opened.
#[derive(Clone, Debug)]
pub struct Found {
    /// Its name.
    pub name: String,
    /// It plays notes. Otherwise it works on a sound.
    pub instrument: bool,
    /// What Summoner opens it by.
    pub plugin: PluginRef,
}

/// A program that scans a whole folder writes down here which file it is about to open, so that it can skip a file that
/// took the computer down. This one opens the one file it was given.
struct NoList;

impl Pedal for NoList {
    fn pending(&mut self, _: &Scan) -> std::io::Result<()> {
        Ok(())
    }

    fn settle(&mut self, _: &ScanReport) -> std::io::Result<()> {
        Ok(())
    }
}

/// The plug-ins in the file at `path` (an absolute path; one file may hold several), or a sentence that says why there
/// are none. `host` is Summoner's host program.
pub fn plug_ins(host: &Path, path: &Path) -> Result<Vec<Found>, String> {
    let shown = path.display();
    if !path.exists() {
        return Err(format!("There is no file or folder at {shown}."));
    }
    let format = match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("vst3") => ScanFormat::Vst3,
        Some(e) if e.eq_ignore_ascii_case("component") => ScanFormat::Au,
        _ => {
            return Err(format!(
                "{shown} is not a plug-in this program can open. It opens .vst3 and, on a Mac, .component."
            ));
        }
    };
    let text = path
        .to_str()
        .ok_or("The path has characters that this program cannot pass on.")?;
    let scan = Scan::new(format, text).map_err(|e| format!("{shown} cannot be opened: {e}."))?;
    let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let report = ScanSupervisor::new(ScanConfig::new(host.into(), env)).scan(&scan, &mut NoList);
    classes(&report.end)
        .map_err(|why| format!("{shown}: {why}"))?
        .iter()
        .map(found)
        .collect()
}

fn classes(end: &ScanEnd) -> Result<&[ScanClass], String> {
    Err(match end {
        ScanEnd::Verdict(ScanVerdict::Ok { descriptions }) if !descriptions.is_empty() => {
            return Ok(descriptions);
        }
        ScanEnd::Verdict(ScanVerdict::Ok { .. }) => "there is no plug-in in it.".into(),
        ScanEnd::Verdict(ScanVerdict::Failed { failure, detail }) => {
            format!("it cannot be opened ({failure:?}). {detail}")
        }
        ScanEnd::Verdict(ScanVerdict::Crashed { .. }) => "it crashed while it was opened.".into(),
        ScanEnd::Verdict(ScanVerdict::Timeout { .. }) => {
            "it did not answer while it was opened.".into()
        }
        ScanEnd::NotRun { why } => format!("Summoner's host program did not start: {why}"),
        other => format!("Summoner's host program could not look into it: {other:?}"),
    })
}

fn found(class: &ScanClass) -> Result<Found, String> {
    let name = class.name().trim().to_string();
    let (instrument, plugin) = match class {
        ScanClass::Vst3(c) => (
            c.categories.iter().any(|c| c == "Instrument"),
            PluginRef::vst3(&c.path, c.class_id.clone(), name.clone()),
        ),
        // An Audio Unit says it in its type: `aumu` is a music device.
        ScanClass::Au(c) => (
            c.au_codes.starts_with("61756d75"),
            PluginRef::au(&c.path, c.au_codes.clone(), name.clone()),
        ),
        _ => return Err(format!("{name}: an unknown kind of plug-in.")),
    };
    Ok(Found {
        plugin: plugin.map_err(|e| format!("{name}: {e}"))?,
        name,
        instrument,
    })
}
