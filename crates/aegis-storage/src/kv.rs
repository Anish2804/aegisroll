//! Key-value backend interface with column families and atomic write batches.
//!
//! The RocksDB/MDBX adapters (ADR-0019) implement [`Kv`]; [`MemKv`] serves tests and the crash
//! simulator. Atomicity contract: a `write` either applies fully and durably, or not at all.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;

use crate::fs::Clock;

/// Column families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cf {
    /// Tree nodes: `hash → birth_version u64 ‖ node encoding`.
    Nodes,
    /// Stale-node index: `stale_version u64 ‖ hash → ()`, ordered by version for pruning.
    Stale,
    /// Retained roots: `version u64 → root`.
    Roots,
    /// Metadata (head, schema version).
    Meta,
}

impl Cf {
    /// All column families.
    pub const ALL: [Cf; 4] = [Cf::Nodes, Cf::Stale, Cf::Roots, Cf::Meta];
    /// Stable name (RocksDB CF / MDBX table name).
    pub fn name(self) -> &'static str {
        match self {
            Cf::Nodes => "nodes",
            Cf::Stale => "stale",
            Cf::Roots => "roots",
            Cf::Meta => "meta",
        }
    }
}

/// One write in a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Insert or overwrite.
    Put(Cf, Vec<u8>, Vec<u8>),
    /// Delete (absent keys are fine).
    Delete(Cf, Vec<u8>),
}

/// An atomic group of writes, applied in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriteBatch {
    /// The writes.
    pub ops: Vec<Op>,
}

impl WriteBatch {
    /// Adds a put.
    pub fn put(&mut self, cf: Cf, k: impl Into<Vec<u8>>, v: impl Into<Vec<u8>>) {
        self.ops.push(Op::Put(cf, k.into(), v.into()));
    }
    /// Adds a delete.
    pub fn delete(&mut self, cf: Cf, k: impl Into<Vec<u8>>) {
        self.ops.push(Op::Delete(cf, k.into()));
    }
}

/// Backend interface.
pub trait Kv {
    /// Point read.
    fn get(&self, cf: Cf, key: &[u8]) -> io::Result<Option<Vec<u8>>>;
    /// Atomic, durable batch write.
    fn write(&self, batch: WriteBatch) -> io::Result<()>;
    /// Entries of `cf` with `start <= key < end`, ascending, at most `limit`.
    fn range(
        &self,
        cf: Cf,
        start: &[u8],
        end: &[u8],
        limit: usize,
    ) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>>;
    /// Number of entries in `cf` (tests, metrics).
    fn count(&self, cf: Cf) -> io::Result<u64>;
    /// Another handle to the same store.
    fn clone_handle(&self) -> Self
    where
        Self: Sized;
}

type MemMap = BTreeMap<(Cf, Vec<u8>), Vec<u8>>;

/// In-memory backend. Clones share the same data (a "reopen" after a simulated crash sees
/// exactly the batches that completed). With a clock, each `write` is one crash-able op.
#[derive(Clone, Debug, Default)]
pub struct MemKv {
    data: Rc<RefCell<MemMap>>,
    clock: Option<Clock>,
}

impl MemKv {
    /// Empty store, no crash injection.
    pub fn new() -> Self {
        Self::default()
    }
    /// Empty store whose writes count against `clock`.
    pub fn with_clock(clock: Clock) -> Self {
        Self {
            data: Rc::default(),
            clock: Some(clock),
        }
    }
}

impl Kv for MemKv {
    fn get(&self, cf: Cf, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        Ok(self.data.borrow().get(&(cf, key.to_vec())).cloned())
    }
    fn write(&self, batch: WriteBatch) -> io::Result<()> {
        if let Some(c) = &self.clock {
            c.borrow_mut().tick()?;
        }
        let mut d = self.data.borrow_mut();
        for op in batch.ops {
            match op {
                Op::Put(cf, k, v) => {
                    d.insert((cf, k), v);
                }
                Op::Delete(cf, k) => {
                    d.remove(&(cf, k));
                }
            }
        }
        Ok(())
    }
    fn range(
        &self,
        cf: Cf,
        start: &[u8],
        end: &[u8],
        limit: usize,
    ) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let d = self.data.borrow();
        Ok(d.range((cf, start.to_vec())..(cf, end.to_vec()))
            .take(limit)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect())
    }
    fn count(&self, cf: Cf) -> io::Result<u64> {
        let n = self.data.borrow().keys().filter(|(c, _)| *c == cf).count();
        u64::try_from(n).map_err(io::Error::other)
    }
    fn clone_handle(&self) -> Self {
        self.clone()
    }
}
