//! The file operations the WAL needs, behind a trait: [`StdFs`] for real disks, [`SimFs`] for
//! deterministic crash simulation (appended bytes are volatile until `sync`; a crash keeps a
//! random prefix of them, i.e. torn writes).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Minimal append-only file system interface (flat directory of named files).
pub trait WalFs {
    /// File names in the directory, sorted.
    fn list(&self) -> io::Result<Vec<String>>;
    /// Whole durable-or-cached content of a file.
    fn read(&self, name: &str) -> io::Result<Vec<u8>>;
    /// Creates an empty file (durably, including the directory entry).
    fn create(&self, name: &str) -> io::Result<()>;
    /// Appends bytes (not durable until [`WalFs::sync`]).
    fn append(&self, name: &str, data: &[u8]) -> io::Result<()>;
    /// Makes previous appends durable (fsync).
    fn sync(&self, name: &str) -> io::Result<()>;
    /// Truncates a file to `len` bytes, durably.
    fn truncate(&self, name: &str, len: u64) -> io::Result<()>;
    /// Removes a file, durably.
    fn remove(&self, name: &str) -> io::Result<()>;
}

/// Real directory on disk.
#[derive(Debug, Clone)]
pub struct StdFs {
    dir: PathBuf,
}

impl StdFs {
    /// Uses (and creates) `dir`.
    pub fn new(dir: impl AsRef<Path>) -> io::Result<Self> {
        std::fs::create_dir_all(dir.as_ref())?;
        Ok(Self {
            dir: dir.as_ref().to_path_buf(),
        })
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn sync_dir(&self) -> io::Result<()> {
        // Makes create/remove/rename durable on POSIX file systems.
        std::fs::File::open(&self.dir)?.sync_all()
    }
}

impl WalFs for StdFs {
    fn list(&self) -> io::Result<Vec<String>> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(&self.dir)? {
            if let Some(n) = e?.file_name().to_str() {
                v.push(n.to_owned());
            }
        }
        v.sort();
        Ok(v)
    }
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let mut b = Vec::new();
        std::fs::File::open(self.path(name))?.read_to_end(&mut b)?;
        Ok(b)
    }
    fn create(&self, name: &str) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path(name))?
            .sync_all()?;
        self.sync_dir()
    }
    fn append(&self, name: &str, data: &[u8]) -> io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(self.path(name))?;
        f.write_all(data)
    }
    fn sync(&self, name: &str) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .append(true)
            .open(self.path(name))?
            .sync_data()
    }
    fn truncate(&self, name: &str, len: u64) -> io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(self.path(name))?;
        f.set_len(len)?;
        f.seek(SeekFrom::End(0))?;
        f.sync_all()
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        std::fs::remove_file(self.path(name))?;
        self.sync_dir()
    }
}

/// Deterministic crash scheduler shared by simulated components: I/O operation number
/// `crash_at` (1-based) and every later one fail as if the machine lost power.
#[derive(Debug, Default)]
pub struct CrashClock {
    ops: u64,
    crash_at: Option<u64>,
}

impl CrashClock {
    /// Counts one operation; errors if the machine has "crashed".
    pub fn tick(&mut self) -> io::Result<()> {
        self.ops = self.ops.saturating_add(1);
        match self.crash_at {
            Some(at) if self.ops >= at => Err(io::Error::other("simulated crash")),
            _ => Ok(()),
        }
    }
    /// Operations counted so far.
    pub fn ops(&self) -> u64 {
        self.ops
    }
    /// Schedules a crash at operation `at` (counted from now), or never.
    pub fn arm(&mut self, at: Option<u64>) {
        self.ops = 0;
        self.crash_at = at;
    }
    /// True once the scheduled crash has fired.
    pub fn crashed(&self) -> bool {
        matches!(self.crash_at, Some(at) if self.ops >= at)
    }
}

/// Shared handle to a [`CrashClock`].
pub type Clock = Rc<RefCell<CrashClock>>;

#[derive(Debug, Default, Clone)]
struct SimFile {
    durable: Vec<u8>,
    volatile: Vec<u8>,
}

/// In-memory file system with explicit durability.
#[derive(Debug, Clone)]
pub struct SimFs {
    files: Rc<RefCell<BTreeMap<String, SimFile>>>,
    clock: Clock,
}

impl SimFs {
    /// An empty simulated directory driven by `clock`.
    pub fn new(clock: Clock) -> Self {
        Self {
            files: Rc::default(),
            clock,
        }
    }
    /// Power loss: every file keeps its durable bytes plus a prefix of its volatile bytes of
    /// length `keep(volatile_len)` (a torn write), then the clock is disarmed.
    pub fn reboot(&self, mut keep: impl FnMut(usize) -> usize) {
        for f in self.files.borrow_mut().values_mut() {
            let n = keep(f.volatile.len()).min(f.volatile.len());
            let torn: Vec<u8> = f.volatile.drain(..).take(n).collect();
            f.durable.extend_from_slice(&torn);
        }
        self.clock.borrow_mut().arm(None);
    }
    fn tick(&self) -> io::Result<()> {
        self.clock.borrow_mut().tick()
    }
    fn with<T>(&self, name: &str, f: impl FnOnce(&mut SimFile) -> T) -> io::Result<T> {
        let mut files = self.files.borrow_mut();
        let file = files
            .get_mut(name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, name.to_owned()))?;
        Ok(f(file))
    }
}

impl WalFs for SimFs {
    fn list(&self) -> io::Result<Vec<String>> {
        Ok(self.files.borrow().keys().cloned().collect())
    }
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        self.with(name, |f| {
            [f.durable.as_slice(), f.volatile.as_slice()].concat()
        })
    }
    fn create(&self, name: &str) -> io::Result<()> {
        self.tick()?;
        let mut files = self.files.borrow_mut();
        if files.contains_key(name) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                name.to_owned(),
            ));
        }
        files.insert(name.to_owned(), SimFile::default());
        Ok(())
    }
    fn append(&self, name: &str, data: &[u8]) -> io::Result<()> {
        self.tick()?;
        self.with(name, |f| f.volatile.extend_from_slice(data))
    }
    fn sync(&self, name: &str) -> io::Result<()> {
        self.tick()?;
        self.with(name, |f| {
            let v = std::mem::take(&mut f.volatile);
            f.durable.extend_from_slice(&v);
        })
    }
    fn truncate(&self, name: &str, len: u64) -> io::Result<()> {
        self.tick()?;
        let len = usize::try_from(len).map_err(io::Error::other)?;
        self.with(name, |f| {
            let mut all = [f.durable.as_slice(), f.volatile.as_slice()].concat();
            all.truncate(len);
            f.durable = all;
            f.volatile.clear();
        })
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        self.tick()?;
        self.files
            .borrow_mut()
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, name.to_owned()))
    }
}
