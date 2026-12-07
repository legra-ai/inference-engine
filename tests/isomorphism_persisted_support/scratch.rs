//! Indexed redb blank/ordinal, forward/inverse and frame state; two cached rows only.
use super::disk::{Db, Key, Left, NATIVE_CACHE, Right, blocking};
use inference_engine::graph_analysis::isomorphism::IsomorphismScratch;
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use std::{io, path::PathBuf};
const TABLES: [TableDefinition<u64, u64>; 7] = [
    TableDefinition::new("source_ord"),
    TableDefinition::new("target_ord"),
    TableDefinition::new("source_key"),
    TableDefinition::new("target_key"),
    TableDefinition::new("forward"),
    TableDefinition::new("inverse"),
    TableDefinition::new("frames"),
];
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub source_count: u64,
    pub target_count: u64,
    pub binds: u64,
    pub unbinds: u64,
    pub finalizations: u64,
    pub cleanup_commits: u64,
    pub highwater: usize,
    pub evictions: u64,
    pub rollback_verified: bool,
    pub poisoned_calls: u64,
}
#[derive(Clone, Copy)]
struct Entry {
    table: usize,
    key: u64,
    value: Option<u64>,
}
pub struct Scratch {
    pub db: Db,
    active: bool,
    poisoned: bool,
    fail_bind: bool,
    fail_finalize: bool,
    // bounded: exactly two optional cached index rows, independent of blank count.
    cache: [Option<Entry>; 2],
    stats: Stats,
}
impl Scratch {
    pub async fn create(path: PathBuf) -> io::Result<Self> {
        let create = path.clone();
        blocking(move || {
            let db = Database::builder()
                .set_cache_size(NATIVE_CACHE)
                .create(create)
                .map_err(io::Error::other)?;
            let tx = db.begin_write().map_err(io::Error::other)?;
            for table in TABLES {
                tx.open_table(table).map_err(io::Error::other)?;
            }
            tx.commit().map_err(io::Error::other)?;
            drop(db);
            Ok(())
        })
        .await?;
        Ok(Self {
            db: Db::open(path).await?,
            active: false,
            poisoned: false,
            fail_bind: false,
            fail_finalize: false,
            cache: [None, None],
            stats: Stats::default(),
        })
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    pub fn inject_bind_failure(&mut self) {
        self.fail_bind = true;
    }
    pub fn inject_finalize_failure(&mut self) {
        self.fail_finalize = true;
    }
    fn check(&mut self) -> io::Result<()> {
        if self.poisoned {
            self.stats.poisoned_calls += 1;
        }
        if !self.active || self.poisoned {
            return Err(io::Error::other("inactive or poisoned scratch"));
        }
        Ok(())
    }
    async fn clear(&mut self) -> io::Result<()> {
        // The private scratch file is this harness's exclusive attempt namespace.
        // Delete one native row per committed transaction, never hold all dirty
        // attempt pages until finalize. Normal writes touch at most two index rows.
        for definition in TABLES {
            loop {
                let removed = self
                    .db
                    .read(move |db| {
                        let tx = db.begin_write().map_err(io::Error::other)?;
                        let removed = {
                            let mut table = tx.open_table(definition).map_err(io::Error::other)?;
                            let key = table
                                .iter()
                                .map_err(io::Error::other)?
                                .next()
                                .map(|entry| {
                                    entry.map(|(key, _)| key.value()).map_err(io::Error::other)
                                })
                                .transpose()?;
                            if let Some(key) = key {
                                table.remove(key).map_err(io::Error::other)?;
                                true
                            } else {
                                false
                            }
                        };
                        if removed {
                            tx.commit().map_err(io::Error::other)?;
                        }
                        Ok(removed)
                    })
                    .await?;
                if !removed {
                    break;
                }
                self.stats.cleanup_commits += 1;
            }
        }
        Ok(())
    }
    async fn get(&mut self, table: usize, key: u64) -> io::Result<Option<u64>> {
        self.check()?;
        for entry in self.cache.iter().flatten() {
            if entry.table == table && entry.key == key {
                return Ok(entry.value);
            }
        }
        let result = self
            .db
            .read(move |db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let table = tx.open_table(TABLES[table]).map_err(io::Error::other)?;
                Ok(table.get(key).map_err(io::Error::other)?.map(|v| v.value()))
            })
            .await;
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                self.poisoned = true;
                return Err(e);
            }
        };
        if self.cache[1].is_some() {
            self.stats.evictions += 1;
        }
        self.cache[1] = self.cache[0];
        self.cache[0] = Some(Entry { table, key, value });
        self.stats.highwater = self
            .stats
            .highwater
            .max(self.cache.iter().flatten().count());
        Ok(value)
    }
    async fn index(&mut self, key: u64, ordinal_table: usize, key_table: usize) -> io::Result<()> {
        self.check()?;
        self.cache = [None, None];
        let result = self
            .db
            .read(move |db| {
                let tx = db.begin_write().map_err(io::Error::other)?;
                {
                    let mut by_key = tx.open_table(TABLES[key_table]).map_err(io::Error::other)?;
                    let exists = by_key.get(key).map_err(io::Error::other)?.is_some();
                    if !exists {
                        let mut by_ordinal = tx
                            .open_table(TABLES[ordinal_table])
                            .map_err(io::Error::other)?;
                        let ordinal = by_ordinal.len().map_err(io::Error::other)?;
                        by_key.insert(key, ordinal).map_err(io::Error::other)?;
                        by_ordinal.insert(ordinal, key).map_err(io::Error::other)?;
                    }
                }
                tx.commit().map_err(io::Error::other)
            })
            .await;
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }
    async fn binding(&mut self, source: u64, target: u64, remove: bool) -> io::Result<()> {
        self.check()?;
        self.cache = [None, None];
        let inject = self.fail_bind;
        self.fail_bind = false;
        let result = self
            .db
            .read(move |db| {
                let tx = db.begin_write().map_err(io::Error::other)?;
                {
                    let mut forward = tx.open_table(TABLES[4]).map_err(io::Error::other)?;
                    let mut inverse = tx.open_table(TABLES[5]).map_err(io::Error::other)?;
                    let f = forward
                        .get(source)
                        .map_err(io::Error::other)?
                        .map(|v| v.value());
                    let i = inverse
                        .get(target)
                        .map_err(io::Error::other)?
                        .map(|v| v.value());
                    if remove {
                        if f != Some(target) || i != Some(source) {
                            return Err(io::Error::other("unbind mismatch"));
                        }
                        forward.remove(source).map_err(io::Error::other)?;
                        inverse.remove(target).map_err(io::Error::other)?;
                    } else {
                        if f.is_some() || i.is_some() {
                            return Err(io::Error::other("nonbijective bind"));
                        }
                        forward.insert(source, target).map_err(io::Error::other)?;
                        if inject {
                            return Err(io::Error::other(
                                "injected failure between native binding writes",
                            ));
                        }
                        inverse.insert(target, source).map_err(io::Error::other)?;
                    }
                }
                tx.commit().map_err(io::Error::other)
            })
            .await;
        if result.is_err() {
            if inject {
                self.stats.rollback_verified = self
                    .db
                    .read(move |db| {
                        let tx = db.begin_read().map_err(io::Error::other)?;
                        let f = tx.open_table(TABLES[4]).map_err(io::Error::other)?;
                        let i = tx.open_table(TABLES[5]).map_err(io::Error::other)?;
                        Ok(f.get(source).map_err(io::Error::other)?.is_none()
                            && i.get(target).map_err(io::Error::other)?.is_none())
                    })
                    .await?;
            }
            self.poisoned = true;
        }
        result
    }
}
impl IsomorphismScratch<Left, Right> for Scratch {
    type Error = io::Error;
    async fn begin(&mut self) -> io::Result<()> {
        if self.active {
            return Err(io::Error::other("scratch lease already held"));
        }
        self.clear().await?;
        self.active = true;
        self.poisoned = false;
        self.cache = [None, None];
        Ok(())
    }
    // Finder reserves one finalize callback. This adapter awaits bounded native
    // record-deletion transactions within it; any I/O refusal remains an error.
    async fn finalize(&mut self) -> io::Result<()> {
        self.stats.finalizations += 1;
        let result = self.clear().await;
        if result.is_ok() {
            self.active = false;
            self.poisoned = false;
            self.cache = [None, None];
        }
        if self.fail_finalize {
            return Err(io::Error::other("injected finalization failure"));
        }
        result
    }
    async fn insert_source(&mut self, key: &Left) -> io::Result<()> {
        self.index(key.raw(), 0, 2).await
    }
    async fn insert_target(&mut self, key: &Right) -> io::Result<()> {
        self.index(key.raw(), 1, 3).await
    }
    async fn counts(&mut self) -> io::Result<(u64, u64)> {
        self.check()?;
        let result = self
            .db
            .read(|db| {
                let tx = db.begin_read().map_err(io::Error::other)?;
                let source = tx
                    .open_table(TABLES[0])
                    .map_err(io::Error::other)?
                    .len()
                    .map_err(io::Error::other)?;
                let target = tx
                    .open_table(TABLES[1])
                    .map_err(io::Error::other)?
                    .len()
                    .map_err(io::Error::other)?;
                Ok((source, target))
            })
            .await;
        match result {
            Ok((s, t)) => {
                self.stats.source_count = s;
                self.stats.target_count = t;
                Ok((s, t))
            }
            Err(e) => {
                self.poisoned = true;
                Err(e)
            }
        }
    }
    async fn source_at(&mut self, n: u64) -> io::Result<Option<Left>> {
        self.get(0, n).await?.map(Left::from_raw).transpose()
    }
    async fn target_at(&mut self, n: u64) -> io::Result<Option<Right>> {
        self.get(1, n).await?.map(Right::from_raw).transpose()
    }
    async fn forward(&mut self, key: &Left) -> io::Result<Option<Right>> {
        self.get(4, key.raw())
            .await?
            .map(Right::from_raw)
            .transpose()
    }
    async fn inverse(&mut self, key: &Right) -> io::Result<Option<Left>> {
        self.get(5, key.raw())
            .await?
            .map(Left::from_raw)
            .transpose()
    }
    async fn bind(&mut self, s: &Left, t: &Right) -> io::Result<()> {
        self.binding(s.raw(), t.raw(), false).await?;
        self.stats.binds += 1;
        Ok(())
    }
    async fn unbind(&mut self, s: &Left, t: &Right) -> io::Result<()> {
        self.binding(s.raw(), t.raw(), true).await?;
        self.stats.unbinds += 1;
        Ok(())
    }
    async fn next_candidate(&mut self, depth: u64) -> io::Result<u64> {
        Ok(self.get(6, depth).await?.unwrap_or(0))
    }
    async fn set_next_candidate(&mut self, depth: u64, next: u64) -> io::Result<()> {
        self.check()?;
        self.cache = [None, None];
        let result = self
            .db
            .read(move |db| {
                let tx = db.begin_write().map_err(io::Error::other)?;
                tx.open_table(TABLES[6])
                    .map_err(io::Error::other)?
                    .insert(depth, next)
                    .map_err(io::Error::other)?;
                tx.commit().map_err(io::Error::other)
            })
            .await;
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }
}
