//! Write-ahead log of blocks (normative: `docs/specs/storage.md` §2).
//!
//! Segments `wal-<firstHeight:020>.log` hold records
//! `len u32 · crc32c(height ‖ payload) u32 · height u64 · payload[len]`, after a 17-byte
//! header `"AEGISWAL" · version u8 · firstHeight u64`. Heights are consecutive across the
//! whole log. Every append is fsynced before it returns, so power loss can damage only the
//! record being written. On open, everything in the **last** segment from its first damaged
//! record on is therefore a torn tail and is truncated. Damage in an earlier segment, a bad
//! header or a height gap is **corruption**, which is reported and never silently dropped.

use std::io;

use crate::crc::crc32c;
use crate::fs::WalFs;

const MAGIC: &[u8; 8] = b"AEGISWAL";
const VERSION: u8 = 1;
const HEADER: usize = 17;
const REC_HEADER: usize = 16;
/// Largest accepted payload (a block); larger lengths are treated as torn/corrupt.
pub const MAX_RECORD: usize = 16 << 20;

/// WAL errors.
#[derive(Debug)]
pub enum WalError {
    /// I/O failure (including a simulated crash).
    Io(io::Error),
    /// Damage that a crash cannot explain.
    Corrupt(String),
}

impl From<io::Error> for WalError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl std::fmt::Display for WalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "wal i/o: {e}"),
            Self::Corrupt(m) => write!(f, "wal corrupt: {m}"),
        }
    }
}

fn seg_name(first: u64) -> String {
    format!("wal-{first:020}.log")
}

fn parse_seg(name: &str) -> Option<u64> {
    name.strip_prefix("wal-")?
        .strip_suffix(".log")?
        .parse()
        .ok()
}

/// What [`Wal::open`] found.
#[derive(Debug, Default)]
pub struct Recovered {
    /// Valid records `(height, payload)` in order.
    pub records: Vec<(u64, Vec<u8>)>,
    /// Bytes discarded from a torn tail (0 if the log was clean).
    pub torn_bytes: u64,
}

/// An open WAL.
#[derive(Debug)]
pub struct Wal<F: WalFs> {
    fs: F,
    /// `(firstHeight, name)` of every segment, ascending.
    segments: Vec<(u64, String)>,
    active_len: u64,
    next_height: Option<u64>,
    segment_limit: u64,
}

impl<F: WalFs> Wal<F> {
    /// Opens the log in `fs`, truncating a torn tail. `segment_limit` is the size after which a
    /// new segment starts.
    pub fn open(fs: F, segment_limit: u64) -> Result<(Self, Recovered), WalError> {
        let mut segments: Vec<(u64, String)> = fs
            .list()?
            .into_iter()
            .filter_map(|n| parse_seg(&n).map(|h| (h, n)))
            .collect();
        segments.sort();
        let mut rec = Recovered::default();
        let mut next: Option<u64> = None;
        let mut active_len = 0u64;
        let count = segments.len();
        for (idx, (first, name)) in segments.iter().enumerate() {
            let last_segment = idx.saturating_add(1) == count;
            let bytes = fs.read(name)?;
            if bytes.len() < HEADER {
                if last_segment {
                    // Crash right after create: rewrite the header.
                    fs.truncate(name, 0)?;
                    fs.append(name, &header(*first))?;
                    fs.sync(name)?;
                    rec.torn_bytes = rec.torn_bytes.saturating_add(bytes.len() as u64);
                    active_len = HEADER as u64;
                    if next.is_some_and(|n| n != *first) {
                        return Err(WalError::Corrupt(format!(
                            "{name}: unexpected first height"
                        )));
                    }
                    next = Some(*first);
                    continue;
                }
                return Err(WalError::Corrupt(format!("{name}: short header")));
            }
            if &bytes[..8] != MAGIC || bytes[8] != VERSION || bytes[9..17] != first.to_be_bytes() {
                return Err(WalError::Corrupt(format!("{name}: bad header")));
            }
            if let Some(n) = next
                && n != *first
            {
                return Err(WalError::Corrupt(format!(
                    "{name}: expected first height {n}"
                )));
            }
            let mut pos = HEADER;
            let mut expect = *first;
            loop {
                match parse_record(&bytes[pos..]) {
                    Parsed::End => break,
                    Parsed::Record {
                        height,
                        payload,
                        size,
                    } => {
                        if height != expect {
                            return Err(WalError::Corrupt(format!(
                                "{name}@{pos}: height {height}, expected {expect}"
                            )));
                        }
                        rec.records.push((height, payload.to_vec()));
                        pos = pos.saturating_add(size);
                        expect = expect.saturating_add(1);
                    }
                    Parsed::Torn => {
                        if !last_segment {
                            return Err(WalError::Corrupt(format!(
                                "{name}@{pos}: damaged record before later segments"
                            )));
                        }
                        let torn = bytes.len().saturating_sub(pos) as u64;
                        fs.truncate(name, pos as u64)?;
                        rec.torn_bytes = rec.torn_bytes.saturating_add(torn);
                        break;
                    }
                }
            }
            next = Some(expect);
            active_len = pos as u64;
        }
        Ok((
            Self {
                fs,
                segments,
                active_len,
                next_height: next,
                segment_limit,
            },
            rec,
        ))
    }

    /// Height the next record must have (`None` for an empty log: any height may start it).
    pub fn next_height(&self) -> Option<u64> {
        self.next_height
    }

    /// Appends a record and makes it durable. Returning `Ok` is the durability point.
    pub fn append(&mut self, height: u64, payload: &[u8]) -> Result<(), WalError> {
        if let Some(n) = self.next_height
            && n != height
        {
            return Err(WalError::Corrupt(format!(
                "append height {height}, expected {n}"
            )));
        }
        if payload.len() > MAX_RECORD {
            return Err(WalError::Corrupt("record too large".into()));
        }
        if self.segments.is_empty() || self.active_len >= self.segment_limit {
            let name = seg_name(height);
            self.fs.create(&name)?;
            self.fs.append(&name, &header(height))?;
            self.fs.sync(&name)?;
            self.segments.push((height, name));
            self.active_len = HEADER as u64;
        }
        let name = &self
            .segments
            .last()
            .ok_or_else(|| WalError::Corrupt("no segment".into()))?
            .1;
        let mut body = Vec::with_capacity(payload.len().saturating_add(8));
        body.extend_from_slice(&height.to_be_bytes());
        body.extend_from_slice(payload);
        let len = u32::try_from(payload.len())
            .map_err(|_| WalError::Corrupt("record too large".into()))?;
        let mut rec = Vec::with_capacity(body.len().saturating_add(8));
        rec.extend_from_slice(&len.to_be_bytes());
        rec.extend_from_slice(&crc32c(&body).to_be_bytes());
        rec.extend_from_slice(&body);
        self.fs.append(name, &rec)?;
        self.fs.sync(name)?;
        self.active_len = self.active_len.saturating_add(rec.len() as u64);
        self.next_height = Some(height.saturating_add(1));
        Ok(())
    }

    /// Removes segments whose records are all `<= height` (already committed to the KV store).
    /// The active segment is kept.
    pub fn checkpoint(&mut self, height: u64) -> Result<(), WalError> {
        while self.segments.len() > 1 {
            let next_first = self.segments[1].0;
            if next_first > height.saturating_add(1) {
                break;
            }
            let (_, name) = self.segments.remove(0);
            self.fs.remove(&name)?;
        }
        Ok(())
    }

    /// Number of segment files.
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
}

fn header(first: u64) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER);
    h.extend_from_slice(MAGIC);
    h.push(VERSION);
    h.extend_from_slice(&first.to_be_bytes());
    h
}

enum Parsed<'a> {
    End,
    Record {
        height: u64,
        payload: &'a [u8],
        size: usize,
    },
    Torn,
}

fn parse_record(b: &[u8]) -> Parsed<'_> {
    if b.is_empty() {
        return Parsed::End;
    }
    if b.len() < REC_HEADER {
        return Parsed::Torn;
    }
    let len = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let crc = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    if len > MAX_RECORD {
        return Parsed::Torn;
    }
    let size = REC_HEADER.saturating_add(len);
    let Some(body) = b.get(8..size) else {
        return Parsed::Torn;
    };
    if crc32c(body) != crc {
        return Parsed::Torn;
    }
    let mut h = [0u8; 8];
    h.copy_from_slice(&body[..8]);
    Parsed::Record {
        height: u64::from_be_bytes(h),
        payload: &body[8..],
        size,
    }
}
