//! On-disk [`Kv`] engines (ADR-0019). Each `write` is one atomic, durable unit: a RocksDB
//! `WriteBatch` with `sync = true`, or one MDBX read-write transaction in `SyncMode::Durable`.

#[cfg(any(feature = "rocksdb", feature = "mdbx"))]
use std::io;
#[cfg(any(feature = "rocksdb", feature = "mdbx"))]
use std::path::Path;
#[cfg(any(feature = "rocksdb", feature = "mdbx"))]
use std::sync::Arc;

#[cfg(any(feature = "rocksdb", feature = "mdbx"))]
use crate::kv::{Cf, Kv, Op, WriteBatch};

#[cfg(any(feature = "rocksdb", feature = "mdbx"))]
fn err(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// RocksDB engine: one column family per [`Cf`].
#[cfg(feature = "rocksdb")]
#[derive(Clone)]
pub struct RocksKv {
    db: Arc<rocksdb::DB>,
}

#[cfg(feature = "rocksdb")]
impl std::fmt::Debug for RocksKv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RocksKv")
    }
}

#[cfg(feature = "rocksdb")]
impl RocksKv {
    /// Opens or creates the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let mut opts = rocksdb::Options::default();
        opts.create_if_missing(true);
        opts.create_missing_column_families(true);
        let db = rocksdb::DB::open_cf(&opts, path, Cf::ALL.map(Cf::name)).map_err(err)?;
        Ok(Self { db: Arc::new(db) })
    }
    fn cf(&self, cf: Cf) -> io::Result<&rocksdb::ColumnFamily> {
        self.db
            .cf_handle(cf.name())
            .ok_or_else(|| err("missing column family"))
    }
}

#[cfg(feature = "rocksdb")]
impl Kv for RocksKv {
    fn get(&self, cf: Cf, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.db.get_cf(self.cf(cf)?, key).map_err(err)
    }
    fn write(&self, batch: WriteBatch) -> io::Result<()> {
        let mut wb = rocksdb::WriteBatch::default();
        for op in batch.ops {
            match op {
                Op::Put(cf, k, v) => wb.put_cf(self.cf(cf)?, k, v),
                Op::Delete(cf, k) => wb.delete_cf(self.cf(cf)?, k),
            }
        }
        let mut wo = rocksdb::WriteOptions::default();
        wo.set_sync(true);
        self.db.write_opt(wb, &wo).map_err(err)
    }
    fn range(
        &self,
        cf: Cf,
        start: &[u8],
        end: &[u8],
        limit: usize,
    ) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let mut out = Vec::new();
        let it = self.db.iterator_cf(
            self.cf(cf)?,
            rocksdb::IteratorMode::From(start, rocksdb::Direction::Forward),
        );
        for item in it {
            let (k, v) = item.map_err(err)?;
            if &*k >= end || out.len() >= limit {
                break;
            }
            out.push((k.to_vec(), v.to_vec()));
        }
        Ok(out)
    }
    fn count(&self, cf: Cf) -> io::Result<u64> {
        let mut n = 0u64;
        for item in self
            .db
            .iterator_cf(self.cf(cf)?, rocksdb::IteratorMode::Start)
        {
            item.map_err(err)?;
            n = n.saturating_add(1);
        }
        Ok(n)
    }
    fn clone_handle(&self) -> Self {
        self.clone()
    }
}

/// MDBX engine: one named table per [`Cf`].
#[cfg(feature = "mdbx")]
#[derive(Clone)]
pub struct MdbxKv {
    db: Arc<libmdbx::Database<libmdbx::NoWriteMap>>,
}

#[cfg(feature = "mdbx")]
impl std::fmt::Debug for MdbxKv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MdbxKv")
    }
}

#[cfg(feature = "mdbx")]
impl MdbxKv {
    /// Opens or creates the database in directory `path` (durable sync mode).
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        std::fs::create_dir_all(path.as_ref())?;
        let opts = libmdbx::DatabaseOptions {
            max_tables: Some(8),
            mode: libmdbx::Mode::ReadWrite(libmdbx::ReadWriteOptions {
                sync_mode: libmdbx::SyncMode::Durable,
                max_size: Some(64 << 30),
                ..Default::default()
            }),
            ..Default::default()
        };
        let db =
            libmdbx::Database::<libmdbx::NoWriteMap>::open_with_options(path, opts).map_err(err)?;
        let txn = db.begin_rw_txn().map_err(err)?;
        for cf in Cf::ALL {
            txn.create_table(Some(cf.name()), libmdbx::TableFlags::default())
                .map_err(err)?;
        }
        txn.commit().map_err(err)?;
        Ok(Self { db: Arc::new(db) })
    }
}

#[cfg(feature = "mdbx")]
impl Kv for MdbxKv {
    fn get(&self, cf: Cf, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let txn = self.db.begin_ro_txn().map_err(err)?;
        let t = txn.open_table(Some(cf.name())).map_err(err)?;
        txn.get::<Vec<u8>>(&t, key).map_err(err)
    }
    fn write(&self, batch: WriteBatch) -> io::Result<()> {
        let txn = self.db.begin_rw_txn().map_err(err)?;
        let tables = Cf::ALL.map(|cf| txn.open_table(Some(cf.name())));
        let table = |cf: Cf| -> io::Result<&libmdbx::Table<'_>> {
            let i = Cf::ALL
                .iter()
                .position(|c| *c == cf)
                .ok_or_else(|| err("unknown cf"))?;
            tables
                .get(i)
                .ok_or_else(|| err("unknown cf"))?
                .as_ref()
                .map_err(err)
        };
        for op in &batch.ops {
            match op {
                Op::Put(cf, k, v) => txn
                    .put(table(*cf)?, k, v, libmdbx::WriteFlags::empty())
                    .map_err(err)?,
                Op::Delete(cf, k) => {
                    txn.del(table(*cf)?, k, None).map_err(err)?;
                }
            }
        }
        txn.commit().map_err(err)?;
        Ok(())
    }
    fn range(
        &self,
        cf: Cf,
        start: &[u8],
        end: &[u8],
        limit: usize,
    ) -> io::Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let txn = self.db.begin_ro_txn().map_err(err)?;
        let t = txn.open_table(Some(cf.name())).map_err(err)?;
        let mut cur = txn.cursor(&t).map_err(err)?;
        let mut out = Vec::new();
        for item in cur.iter_from::<Vec<u8>, Vec<u8>>(start) {
            let (k, v) = item.map_err(err)?;
            if k.as_slice() >= end || out.len() >= limit {
                break;
            }
            out.push((k, v));
        }
        Ok(out)
    }
    fn count(&self, cf: Cf) -> io::Result<u64> {
        let txn = self.db.begin_ro_txn().map_err(err)?;
        let t = txn.open_table(Some(cf.name())).map_err(err)?;
        let stat = txn.table_stat(&t).map_err(err)?;
        u64::try_from(stat.entries()).map_err(err)
    }
    fn clone_handle(&self) -> Self {
        self.clone()
    }
}
