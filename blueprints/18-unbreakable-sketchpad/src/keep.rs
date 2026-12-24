//! Keeping the tune: every edit goes into a log, and a save makes the log and the tune's file last, together.
//!
//! ```text
//!  your thread                 the keeper's thread                          the disk
//!  ───────────                 ───────────────────                          ────────
//!  an edit ──► Keeper ───────► Book::save: append the edits ───────────────► logs/edits.log
//!  "is it safe?" ◄── Status ◄─ commit the log and the tune's file as one ──► tune.txt
//! ```
//!
//! **One rule: an edit is called safe only after the commit that holds it has come back.** Until then it may be lost, and
//! the screen says so.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use tapestry_store::io::{Io, RawPath};
use tapestry_store::{AppInfo, FilePath, LogName, Mode, OpenError, OpenOptions, Store};

use crate::tune::{Edit, Sketch};

/// The edits, one in a line. It is only ever added to.
const EDITS: &str = "logs/edits.log";
/// The tune as somebody can read it, and how many edits have made it.
const TUNE: &str = "tune.txt";

/// Who writes here. The store notes it, so that it can say who left a project without closing it.
pub fn options() -> OpenOptions {
    OpenOptions::read_write(AppInfo::new(
        "unbreakable-sketchpad",
        env!("CARGO_PKG_VERSION"),
    ))
}

/// What there was when the book was opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// All edits, in their order.
    pub edits: Vec<Edit>,
    /// How many of them no save had finished. They were in the log all the same.
    pub unsaved: usize,
    /// The last program that wrote here did not close it: it was ended, or the power went.
    pub cut: bool,
    /// When the last save was. None: there has been none.
    pub saved: Option<SystemTime>,
}

/// The project folder. `D` opens the door to the disk, and is asked again after a failure.
pub struct Book<I: Io, D> {
    door: D,
    store: Option<Store<I>>,
    /// Edits in the log.
    written: usize,
    /// Edits that a commit has made last.
    safe: usize,
}

impl<I: Io, D: FnMut() -> io::Result<I>> Book<I, D> {
    /// Opens the folder behind `door`, or begins it.
    pub fn open(door: D) -> Result<(Book<I, D>, Found), String> {
        let mut book = Book {
            door,
            store: None,
            written: 0,
            safe: 0,
        };
        let found = book.enter()?;
        Ok((book, found))
    }

    /// Makes these edits last, all of them, from the first. Only what is new is written. It gives how many are safe.
    ///
    /// After an error nothing that was safe is lost, and the next call begins with a look at what the disk really has.
    pub fn save(&mut self, edits: &[Edit]) -> Result<usize, String> {
        if self.store.is_none() {
            let found = self.enter()?;
            if !edits.starts_with(&found.edits) {
                return Err("somebody else has written into this tune".into());
            }
        }
        let done = self.write(edits);
        if done.is_err() {
            self.store = None;
        }
        done
    }

    fn write(&mut self, edits: &[Edit]) -> Result<usize, String> {
        let store = self.store.as_mut().ok_or("the tune is not open")?;
        let log = log()?;
        for edit in &edits[self.written..] {
            store
                .append(&log, edit.to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            self.written += 1;
        }
        if let Some(last) = store.last_appended(&log)
            && self.safe < self.written
        {
            let page = page(edits);
            let mut commit = store.begin();
            commit
                .write_file(tune_file()?, page.into_bytes())
                .commit_log(log, last);
            store.commit(commit).map_err(|e| e.to_string())?;
            self.safe = self.written;
        }
        Ok(self.safe)
    }

    /// Opens the store and reads the edits: those that were committed, and those that came after.
    fn enter(&mut self) -> Result<Found, String> {
        let log = log()?;
        let mut saved = None;
        let opened = (self.door)().and_then(|io| {
            saved = io.metadata(&RawPath::from(TUNE))?.map(|m| m.modified);
            Ok(Store::open(io, options()))
        });
        let (mut store, report) = match opened {
            Ok(Ok(opened)) => opened,
            Ok(Err(OpenError::NotAProject)) => {
                let io = (self.door)().map_err(|e| e.to_string())?;
                let store = Store::create(io, options()).map_err(|e| e.to_string())?;
                (store, Default::default())
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(e) => return Err(e.to_string()),
        };
        if store.mode() != Mode::ReadWrite {
            return Err("this folder is damaged, and nothing in it was changed".into());
        }
        if store.manifest().log(&log).is_none() {
            let mut commit = store.begin();
            commit.create_log(log.clone());
            store.commit(commit).map_err(|e| e.to_string())?;
        }
        let mut edits = Vec::new();
        for record in store.committed(&log).map_err(|e| e.to_string())? {
            edits.push(read(&record.map_err(|e| e.to_string())?.payload)?);
        }
        let safe = edits.len();
        // The file and the log were committed as one, so they tell the same story.
        if safe > 0 {
            let file = store.read_file(&tune_file()?).map_err(|e| e.to_string())?;
            if file != page(&edits).as_bytes() {
                return Err("the tune and its edits do not belong together".into());
            }
        }
        for record in store.uncommitted(&log).map_err(|e| e.to_string())? {
            edits.push(read(&record.payload)?);
        }
        self.store = Some(store);
        (self.written, self.safe) = (edits.len(), safe);
        Ok(Found {
            unsaved: edits.len() - safe,
            cut: report.previous_writer.is_some(),
            saved,
            edits,
        })
    }

    /// Closes the folder, so that the next one to open it knows that nothing was cut.
    pub fn close(mut self) -> Result<(), String> {
        match self.store.take() {
            Some(store) => store.close().map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }
}

fn log() -> Result<LogName, String> {
    LogName::new(EDITS).map_err(|e| e.to_string())
}

fn tune_file() -> Result<FilePath, String> {
    FilePath::new(TUNE).map_err(|e| e.to_string())
}

/// What stands in the tune's file.
fn page(edits: &[Edit]) -> String {
    format!("{} edits\n{}", edits.len(), Sketch::of(edits).tune())
}

fn read(line: &[u8]) -> Result<Edit, String> {
    let line = String::from_utf8_lossy(line);
    Edit::from_line(&line).ok_or_else(|| format!("an edit that this program does not know: {line}"))
}

/// How the keeping goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// So many edits, from the first, will never be lost.
    pub safe: usize,
    /// Why the last save failed. The keeper tries again.
    pub trouble: Option<String>,
}

/// A thread that keeps the edits. A slow disk makes "safe" come later. It never makes anybody wait, neither the hand nor
/// the sound.
#[derive(Debug)]
pub struct Keeper {
    edits: mpsc::Sender<Edit>,
    status: Arc<Mutex<Status>>,
    thread: JoinHandle<Result<(), String>>,
}

/// How long the keeper waits after a failed save.
const AGAIN: Duration = Duration::from_millis(500);

impl Keeper {
    /// Takes over a book that was just opened, with what was found in it.
    pub fn start<I, D>(mut book: Book<I, D>, found: Vec<Edit>) -> Keeper
    where
        I: Io,
        D: FnMut() -> io::Result<I> + Send + 'static,
    {
        let (edits, arrive) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let told = status.clone();
        let thread = std::thread::spawn(move || {
            let mut all = found;
            loop {
                let saved = book.save(&all);
                let failed = saved.is_err();
                {
                    let mut status = lock(&told);
                    match saved {
                        Ok(safe) => {
                            *status = Status {
                                safe,
                                trouble: None,
                            }
                        }
                        Err(why) => status.trouble = Some(why),
                    }
                }
                // Whatever came while the last save ran goes into one save.
                let next = if failed {
                    arrive.recv_timeout(AGAIN)
                } else {
                    arrive
                        .recv()
                        .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };
                match next {
                    Ok(edit) => all.push(edit),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        book.save(&all)?;
                        return book.close();
                    }
                }
                all.extend(arrive.try_iter());
            }
        });
        Keeper {
            edits,
            status,
            thread,
        }
    }

    /// Hands an edit over. This never waits for the disk.
    pub fn keep(&self, edit: Edit) {
        // The thread ends only after this sender is gone.
        let _ = self.edits.send(edit);
    }

    /// How it goes.
    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    /// Saves what is left and closes the folder. Whoever ends the program without this loses nothing that was safe.
    pub fn finish(self) -> Result<(), String> {
        drop(self.edits);
        self.thread
            .join()
            .map_err(|_| "the keeper has stopped".to_string())?
    }
}

fn lock(status: &Mutex<Status>) -> MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(PoisonError::into_inner)
}
