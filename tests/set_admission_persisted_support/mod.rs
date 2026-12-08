//! Test-only persisted adapter; publication and global admission remain outside this fixture.
mod cleanup;
mod disk;
mod source;
mod store;
use disk::{Db, blocking};
use inference_engine::graph_analysis::admission::{AdmissionLimits, DatasetAdmission};
pub use source::{Source, Term};
use std::{
    io,
    num::NonZeroU64,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};
pub use store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Equal,
    Subset,
    Foreign,
    EmptyConflict,
    EmptyFirst,
    Renamed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    GraphEof,
    CatalogEof,
    CancelEof,
    Index,
    Seal,
    CancelSeal,
    PendingGraph,
}
pub struct Harness {
    pub source: Source,
    pub store: Store,
    root: PathBuf,
}
impl Harness {
    pub async fn open(case: Case, fault: Fault) -> io::Result<Self> {
        let root = blocking(|| Ok(tempfile::tempdir()?.keep())).await?;
        let source_db = Db::open(root.join("source.redb")).await?;
        source::populate(&source_db, case).await?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let source = Source {
            db: source_db,
            cancelled: cancelled.clone(),
            paused: Arc::new(AtomicBool::new(false)),
            fault,
        };
        let store = Store::new(root.join("candidate.redb"), cancelled, fault).await?;
        Ok(Self {
            source,
            store,
            root,
        })
    }
    pub async fn corrupt_one_member(&self) -> io::Result<()> {
        self.store
            .db
            .operation(|db| {
                let tx = db.begin_write().map_err(disk::error)?;
                {
                    let mut table = tx.open_table(disk::MEMBERS).map_err(disk::error)?;
                    table.remove((0, 0, 100, 200)).map_err(disk::error)?;
                    table.insert((0, 999, 100, 200), 0).map_err(disk::error)?;
                }
                tx.commit().map_err(disk::error)
            })
            .await
    }
    pub async fn output_state(&self) -> io::Result<(u64, u64, bool)> {
        self.store.db.state().await
    }
    pub async fn reopen(&mut self, candidate: PathBuf) -> io::Result<(u64, u64, bool)> {
        // Close the entire original output database, then independently reopen its file.
        let replacement = Store::new(
            self.root.join("unused.redb"),
            self.source.cancelled.clone(),
            Fault::None,
        )
        .await?;
        let old = std::mem::replace(&mut self.store, replacement);
        blocking(move || {
            drop(old);
            Ok(())
        })
        .await?;
        let reopened = Db::open(candidate).await?;
        let result = reopened.verify_candidate().await;
        blocking(move || {
            drop(reopened);
            Ok(())
        })
        .await?;
        result
    }
    pub async fn close(self) -> io::Result<()> {
        let root = self.root.clone();
        blocking(move || {
            drop(self);
            Ok(())
        })
        .await?;
        tokio::fs::remove_dir_all(root).await
    }
}
pub fn admission() -> DatasetAdmission {
    DatasetAdmission::new(AdmissionLimits::new(NonZeroU64::new(100_000).unwrap()))
}
