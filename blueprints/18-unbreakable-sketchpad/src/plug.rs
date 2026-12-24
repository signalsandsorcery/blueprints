//! Pulling the plug, at a chosen step of a save.
//!
//! Everything that `tapestry-store` changes on a disk goes through one door, its trait [`Io`]. This is a door that counts,
//! and at the chosen step the program is cut off: the steps before it are done, that one and all after it are not.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use tapestry_store::io::{Entry, Identity, Io, IoFile, Meta, RawPath, SyncMarker, VolumeInfo};

/// The plug. Clones are the same plug.
#[derive(Clone, Debug)]
pub struct Plug {
    /// Steps still to go. 0: nobody pulls.
    left: Arc<AtomicU64>,
    /// What happens then. It must not come back.
    cut: fn(),
}

impl Plug {
    /// A plug that nobody pulls yet.
    pub fn new(cut: fn()) -> Plug {
        Plug {
            left: Arc::default(),
            cut,
        }
    }

    /// Cuts at this step from now, 1 being the next.
    pub fn pull_at(&self, step: u64) {
        self.left.store(step, Ordering::SeqCst);
    }

    /// Whether it is to be cut at a step that has not come yet.
    pub fn is_waiting(&self) -> bool {
        self.left.load(Ordering::SeqCst) > 0
    }

    fn step(&self) {
        let one_less = |left: u64| left.checked_sub(1);
        if self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, one_less)
            == Ok(1)
        {
            (self.cut)();
        }
    }
}

/// The disk behind a plug.
#[derive(Debug)]
pub struct Plugged<I> {
    io: I,
    plug: Plug,
}

impl<I> Plugged<I> {
    /// Puts the plug before a disk.
    pub fn new(io: I, plug: Plug) -> Plugged<I> {
        Plugged { io, plug }
    }

    fn file<F>(&self, io: F) -> Plugged<F> {
        Plugged {
            io,
            plug: self.plug.clone(),
        }
    }
}

impl<F: IoFile> IoFile for Plugged<F> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.io.read_at(offset, buf)
    }
    fn size(&mut self) -> io::Result<u64> {
        self.io.size()
    }
    fn write_all_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.plug.step();
        self.io.write_all_at(offset, buf)
    }
    fn set_len(&mut self, len: u64) -> io::Result<()> {
        self.plug.step();
        self.io.set_len(len)
    }
    fn fsync(&mut self) -> io::Result<()> {
        self.plug.step();
        self.io.fsync()
    }
}

impl<I: Io> Io for Plugged<I> {
    type File = Plugged<I::File>;
    type Lock = Plugged<I::Lock>;

    fn root_identity_by_handle(&self) -> io::Result<Identity> {
        self.io.root_identity_by_handle()
    }
    fn root_identity_by_path(&self) -> io::Result<Option<Identity>> {
        self.io.root_identity_by_path()
    }
    fn volume(&self) -> io::Result<VolumeInfo> {
        self.io.volume()
    }
    fn sync_markers(&self, extra: &[String]) -> io::Result<Vec<SyncMarker>> {
        self.io.sync_markers(extra)
    }
    fn now(&self) -> SystemTime {
        self.io.now()
    }
    fn host_name(&self) -> String {
        self.io.host_name()
    }
    fn process_id(&self) -> u32 {
        self.io.process_id()
    }
    fn metadata(&self, p: &RawPath) -> io::Result<Option<Meta>> {
        self.io.metadata(p)
    }
    fn list(&self, dir: &RawPath) -> io::Result<Vec<Entry>> {
        self.io.list(dir)
    }
    fn open_read(&self, p: &RawPath) -> io::Result<Self::File> {
        self.io.open_read(p).map(|f| self.file(f))
    }
    fn open_write(&self, p: &RawPath) -> io::Result<Self::File> {
        self.io.open_write(p).map(|f| self.file(f))
    }
    fn create_new(&self, p: &RawPath) -> io::Result<Self::File> {
        self.plug.step();
        self.io.create_new(p).map(|f| self.file(f))
    }
    fn create_dir(&self, p: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.create_dir(p)
    }
    fn rename(&self, from: &RawPath, to: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.rename(from, to)
    }
    fn link(&self, existing: &RawPath, new: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.link(existing, new)
    }
    fn remove_file(&self, p: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.remove_file(p)
    }
    fn remove_dir(&self, p: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.remove_dir(p)
    }
    fn fsync_dir(&self, dir: &RawPath) -> io::Result<()> {
        self.plug.step();
        self.io.fsync_dir(dir)
    }
    fn barrier(&self) -> io::Result<()> {
        self.plug.step();
        self.io.barrier()
    }
    fn try_lock(&self, p: &RawPath) -> io::Result<Option<Self::Lock>> {
        self.plug.step();
        Ok(self.io.try_lock(p)?.map(|lock| self.file(lock)))
    }
}
