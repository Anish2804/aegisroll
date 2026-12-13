//! The durable serial executor (normative: `docs/specs/storage.md` §5).
//!
//! Per block: (1) run the pure STF in memory; an invalid block writes nothing. (2) Append the
//! block to the WAL and fsync: the **durability point**, after which the block survives any
//! crash. (3) Commit nodes, stale index, root and head in one atomic KV batch. (4) Maintenance:
//! prune versions older than the retention window, checkpoint WAL segments.
//!
//! Recovery: read the head from the KV store, replay every WAL record above it through the
//! same STF (determinism makes the replay reproduce the lost commit exactly), then re-run
//! maintenance, which a crash may have interrupted after the last commit.

use std::io;

use aegis_crypto::B256;
use aegis_state::EMPTY;
use aegis_stf::{BlockOutput, Genesis, StfError, apply_block};
use aegis_storage::{Cf, Kv, KvNodes, Wal, WalError, WalFs, WriteBatch, prune, stage_version};

use crate::wire::Block;

const HEAD_KEY: &[u8] = b"head";

/// Executor configuration.
#[derive(Clone, Copy, Debug)]
pub struct ExecConfig {
    /// Versions kept for proofs and snapshots (≥ 1; the head is always kept).
    pub retain_versions: u64,
    /// WAL segment size limit in bytes.
    pub segment_limit: u64,
    /// Checkpoint the WAL every this many blocks.
    pub checkpoint_every: u64,
}

impl Default for ExecConfig {
    fn default() -> Self {
        Self {
            retain_versions: 64,
            segment_limit: 8 << 20,
            checkpoint_every: 32,
        }
    }
}

/// Latest committed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Block height (0 = genesis).
    pub height: u64,
    /// State root.
    pub root: B256,
}

/// Executor errors.
#[derive(Debug)]
pub enum ExecError {
    /// The block is invalid (nothing was written).
    Stf(StfError),
    /// Block number is not head + 1.
    WrongHeight {
        /// head + 1.
        expected: u64,
        /// Block number.
        got: u64,
    },
    /// WAL failure.
    Wal(WalError),
    /// KV failure (including a simulated crash).
    Io(io::Error),
    /// Persistent state is inconsistent.
    Corrupt(String),
}

impl From<io::Error> for ExecError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<WalError> for ExecError {
    fn from(e: WalError) -> Self {
        Self::Wal(e)
    }
}

impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stf(e) => write!(f, "invalid block: {e}"),
            Self::WrongHeight { expected, got } => write!(f, "block {got}, expected {expected}"),
            Self::Wal(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "storage: {e}"),
            Self::Corrupt(m) => write!(f, "corrupt node state: {m}"),
        }
    }
}

/// What [`SerialExecutor::open`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    /// Genesis was written (fresh store).
    pub initialized: bool,
    /// Blocks replayed from the WAL.
    pub replayed: u64,
    /// Torn WAL bytes discarded.
    pub torn_bytes: u64,
}

/// Durable serial executor.
#[derive(Debug)]
pub struct SerialExecutor<K: Kv, F: WalFs> {
    kv: K,
    wal: Wal<F>,
    head: Head,
    cfg: ExecConfig,
}

fn decode_head(b: &[u8]) -> Option<Head> {
    if b.len() != 40 {
        return None;
    }
    Some(Head {
        height: u64::from_be_bytes(b.get(..8)?.try_into().ok()?),
        root: b.get(8..40)?.try_into().ok()?,
    })
}

impl<K: Kv, F: WalFs> SerialExecutor<K, F> {
    /// Opens (or initializes from `genesis`) and recovers.
    pub fn open(
        kv: K,
        fs: F,
        genesis: &Genesis,
        cfg: ExecConfig,
    ) -> Result<(Self, RecoveryReport), ExecError> {
        let mut report = RecoveryReport::default();
        let head = match kv.get(Cf::Meta, HEAD_KEY)? {
            Some(b) => decode_head(&b).ok_or_else(|| ExecError::Corrupt("head encoding".into()))?,
            None => {
                let updates = genesis.updates().map_err(ExecError::Stf)?;
                let batch = aegis_state::apply(
                    &KvNodes {
                        kv: kv.clone_handle(),
                    },
                    EMPTY,
                    &updates,
                )
                .map_err(|e| ExecError::Stf(StfError::Tree(e)))?;
                let mut wb = WriteBatch::default();
                stage_version(&mut wb, 0, &batch);
                let head = Head {
                    height: 0,
                    root: batch.root,
                };
                wb.put(Cf::Meta, HEAD_KEY.to_vec(), head_bytes(&head));
                kv.write(wb)?;
                report.initialized = true;
                head
            }
        };
        let (wal, rec) = Wal::open(fs, cfg.segment_limit)?;
        report.torn_bytes = rec.torn_bytes;
        let mut ex = Self { kv, wal, head, cfg };
        for (h, payload) in rec.records {
            if h <= ex.head.height {
                continue;
            }
            if h != ex.head.height.saturating_add(1) {
                return Err(ExecError::Corrupt(format!(
                    "WAL resumes at {h}, head is {}",
                    ex.head.height
                )));
            }
            let block = Block::decode(&payload)
                .map_err(|e| ExecError::Corrupt(format!("WAL block {h}: {e}")))?;
            if block.ctx.number != h {
                return Err(ExecError::Corrupt(format!(
                    "WAL record {h} holds block {}",
                    block.ctx.number
                )));
            }
            // A logged block was valid when logged; failing now means state diverged.
            let (_, batch) = ex
                .run(&block)
                .map_err(|e| ExecError::Corrupt(format!("replay of block {h} failed: {e}")))?;
            ex.commit(h, &batch)?;
            report.replayed = report.replayed.saturating_add(1);
        }
        // Finish maintenance a crash may have interrupted after the last durable commit
        // (pruning and checkpointing are idempotent). Found by the crash-injection harness.
        ex.maintain()?;
        Ok((ex, report))
    }

    /// Current head.
    pub fn head(&self) -> Head {
        self.head
    }

    /// Backend handle (tests, snapshots).
    pub fn kv(&self) -> &K {
        &self.kv
    }

    fn run(&self, block: &Block) -> Result<(BlockOutput, aegis_state::UpdateBatch), ExecError> {
        apply_block(
            &KvNodes {
                kv: self.kv.clone_handle(),
            },
            self.head.root,
            &block.ctx,
            &block.items,
        )
        .map_err(ExecError::Stf)
    }

    fn commit(&mut self, height: u64, batch: &aegis_state::UpdateBatch) -> Result<(), ExecError> {
        let mut wb = WriteBatch::default();
        stage_version(&mut wb, height, batch);
        let head = Head {
            height,
            root: batch.root,
        };
        wb.put(Cf::Meta, HEAD_KEY.to_vec(), head_bytes(&head));
        self.kv.write(wb)?;
        self.head = head;
        self.maintain()
    }

    fn maintain(&mut self) -> Result<(), ExecError> {
        let h = self.head.height;
        let retain = self.cfg.retain_versions.max(1);
        if h >= retain {
            let oldest = h.saturating_add(1).saturating_sub(retain);
            while prune(&self.kv, oldest, 4096)? > 0 {}
        }
        if self.cfg.checkpoint_every > 0 && h.is_multiple_of(self.cfg.checkpoint_every) {
            self.wal.checkpoint(h)?;
        }
        Ok(())
    }

    /// Executes and durably commits the next block. `Ok` means the block is in the WAL and
    /// survives a crash. Any `Wal`/`Io` error is fatal for this handle: drop it and
    /// [`SerialExecutor::open`] again (the block may or may not have reached the WAL).
    pub fn execute(&mut self, block: &Block) -> Result<BlockOutput, ExecError> {
        let expected = self.head.height.saturating_add(1);
        if block.ctx.number != expected {
            return Err(ExecError::WrongHeight {
                expected,
                got: block.ctx.number,
            });
        }
        let (out, batch) = self.run(block)?;
        self.wal.append(block.ctx.number, &block.encode())?;
        self.commit(block.ctx.number, &batch)?;
        Ok(out)
    }
}

fn head_bytes(h: &Head) -> Vec<u8> {
    [h.height.to_be_bytes().as_slice(), h.root.as_slice()].concat()
}
