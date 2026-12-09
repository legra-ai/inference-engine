//! Exact persisted output indexes and a two-entry positive-membership cache.
use super::{
    Fault,
    disk::{COUNTS, Db, MEMBERS, META, NAMES, error},
    source::{Name, Term},
};
use inference_engine::graph_analysis::admission::{DatasetSetStore, GraphEntry, MemberMark};
use redb::{ReadableTable, ReadableTableMetadata};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub highwater: usize,
    pub evictions: u64,
    pub cache_hits: u64,
    pub cleanup_commits: u64,
    pub aborts: u64,
}
pub struct Store {
    pub db: Db,
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    fault: Fault,
    inserts: u64,
    pub cleanup_limit: u64,
    failed_cleanup: bool,
    // bounded: two exact positive membership keys, independently of graph cardinality.
    cache: VecDeque<(u64, u64, u64, u64)>,
    stats: Stats,
}
impl Store {
    pub async fn new(path: PathBuf, cancelled: Arc<AtomicBool>, fault: Fault) -> io::Result<Self> {
        let db = Db::open(path.clone()).await?;
        db.operation(|db| {
            let tx = db.begin_write().map_err(error)?;
            {
                tx.open_table(NAMES).map_err(error)?;
                tx.open_table(MEMBERS).map_err(error)?;
                tx.open_table(COUNTS).map_err(error)?;
                tx.open_table(META).map_err(error)?;
            }
            tx.commit().map_err(error)
        })
        .await?;
        Ok(Self {
            db,
            path,
            cancelled,
            fault,
            inserts: 0,
            cleanup_limit: 128,
            failed_cleanup: false,
            cache: VecDeque::with_capacity(2),
            stats: Stats::default(),
        })
    }
    pub const fn stats(&self) -> Stats {
        self.stats
    }
    fn remember(&mut self, key: (u64, u64, u64, u64)) {
        if self.cache.contains(&key) {
            return;
        }
        if self.cache.len() == 2 {
            self.cache.pop_front();
            self.stats.evictions += 1;
        }
        self.cache.push_back(key);
        self.stats.highwater = self.stats.highwater.max(self.cache.len());
    }
}
impl DatasetSetStore<Name, Term> for Store {
    type Slot = u64;
    type Candidate = PathBuf;
    type Error = io::Error;
    async fn begin(&mut self) -> io::Result<()> {
        if self.failed_cleanup {
            return Err(io::Error::other("failed abort remains quarantined"));
        }
        self.db
            .operation(|db| {
                let tx = db.begin_write().map_err(error)?;
                {
                    let mut meta = tx.open_table(META).map_err(error)?;
                    if meta.len().map_err(error)? != 0 {
                        return Err(io::Error::other("not fresh"));
                    }
                    meta.insert(0, 0).map_err(error)?;
                }
                tx.commit().map_err(error)
            })
            .await
    }
    async fn entry(&mut self, name: Option<&Name>) -> io::Result<GraphEntry<u64>> {
        let name = name.map_or((0, 0), |n| (1, n.0));
        self.db
            .operation(move |db| {
                let tx = db.begin_write().map_err(error)?;
                let result;
                {
                    let mut names = tx.open_table(NAMES).map_err(error)?;
                    let existing = names.get(name).map_err(error)?.map(|v| v.value());
                    result = if let Some(slot) = existing {
                        let count = tx
                            .open_table(COUNTS)
                            .map_err(error)?
                            .get(slot)
                            .map_err(error)?
                            .ok_or_else(|| io::Error::other("unsealed prior graph"))?
                            .value();
                        GraphEntry {
                            slot,
                            is_new: false,
                            unique_triples: count,
                        }
                    } else {
                        let mut meta = tx.open_table(META).map_err(error)?;
                        let slot = meta
                            .get(0)
                            .map_err(error)?
                            .ok_or_else(|| io::Error::other("not begun"))?
                            .value();
                        meta.insert(
                            0,
                            slot.checked_add(1)
                                .ok_or_else(|| io::Error::other("slot overflow"))?,
                        )
                        .map_err(error)?;
                        names.insert(name, slot).map_err(error)?;
                        GraphEntry {
                            slot,
                            is_new: true,
                            unique_triples: 0,
                        }
                    };
                }
                tx.commit().map_err(error)?;
                Ok(result)
            })
            .await
    }
    async fn insert(&mut self, slot: &u64, triple: &[Term; 3]) -> io::Result<bool> {
        let key = (*slot, triple[0].0, triple[1].0, triple[2].0);
        if self.cache.contains(&key) {
            self.stats.cache_hits += 1;
            return Ok(false);
        }
        self.inserts += 1;
        let fail = self.fault == Fault::Index && self.inserts == 3;
        let novel = self
            .db
            .operation(move |db| {
                let tx = db.begin_write().map_err(error)?;
                let novel = {
                    let mut table = tx.open_table(MEMBERS).map_err(error)?;
                    table.insert(key, 0).map_err(error)?.is_none()
                };
                // The injected failure happens after a native write, before commit: atomic rollback.
                if fail {
                    return Err(io::Error::other("atomic member index failure"));
                }
                tx.commit().map_err(error)?;
                Ok(novel)
            })
            .await?;
        self.remember(key);
        Ok(novel)
    }
    async fn seal_graph(&mut self, slot: &u64, count: u64) -> io::Result<()> {
        let slot = *slot;
        self.db
            .operation(move |db| {
                let tx = db.begin_write().map_err(error)?;
                tx.open_table(COUNTS)
                    .map_err(error)?
                    .insert(slot, count)
                    .map_err(error)?;
                tx.commit().map_err(error)
            })
            .await
    }
    async fn mark(
        &mut self,
        slot: &u64,
        ordinal: u64,
        triple: &[Term; 3],
    ) -> io::Result<MemberMark> {
        let key = (*slot, triple[0].0, triple[1].0, triple[2].0);
        let result = self
            .db
            .operation(move |db| {
                let tx = db.begin_write().map_err(error)?;
                let result = {
                    let mut table = tx.open_table(MEMBERS).map_err(error)?;
                    let prior = table.get(key).map_err(error)?.map(|v| v.value());
                    match prior {
                        None => MemberMark::Absent,
                        Some(prior) if prior == ordinal => MemberMark::Repeated,
                        Some(_) => {
                            table.insert(key, ordinal).map_err(error)?;
                            MemberMark::First
                        }
                    }
                };
                tx.commit().map_err(error)?;
                Ok(result)
            })
            .await?;
        if result != MemberMark::Absent {
            self.remember(key);
        }
        Ok(result)
    }
    async fn seal(&mut self) -> io::Result<PathBuf> {
        self.db
            .operation(|db| {
                let tx = db.begin_write().map_err(error)?;
                tx.open_table(META)
                    .map_err(error)?
                    .insert(1, 1)
                    .map_err(error)?;
                tx.commit().map_err(error)
            })
            .await?;
        if self.fault == Fault::Seal {
            return Err(io::Error::other("failed provisional seal"));
        }
        if self.fault == Fault::CancelSeal {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(self.path.clone())
    }
    async fn abort(&mut self) -> io::Result<()> {
        self.stats.aborts += 1;
        self.cache.clear();
        // Failed cleanup poisons the attempt even after the final real index row is gone.
        self.failed_cleanup = true;
        super::cleanup::clear(
            &self.db,
            self.cleanup_limit,
            &mut self.stats.cleanup_commits,
        )
        .await?;
        self.failed_cleanup = false;
        Ok(())
    }
}
