//! All synchronous native redb primitives execute behind one audited async boundary.
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use std::{io, path::PathBuf, sync::Arc};

pub const SOURCE_NAMES: TableDefinition<u64, u64> = TableDefinition::new("declarations");
pub const SOURCE_ROWS: TableDefinition<(u64, u64), (u64, u64, u64)> =
    TableDefinition::new("source");
pub const NAMES: TableDefinition<(u8, u64), u64> = TableDefinition::new("names");
pub const MEMBERS: TableDefinition<(u64, u64, u64, u64), u64> = TableDefinition::new("members");
pub const COUNTS: TableDefinition<u64, u64> = TableDefinition::new("counts");
pub const META: TableDefinition<u8, u64> = TableDefinition::new("state");
pub fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    // Audited boundary: native transaction I/O, iteration and final redb handle close.
    tokio::task::spawn_blocking(f).await.map_err(error)?
}
#[derive(Clone)]
pub struct Db(pub Arc<Database>);
impl Db {
    pub async fn open(path: PathBuf) -> io::Result<Self> {
        blocking(move || {
            Ok(Self(Arc::new(
                Database::builder()
                    .set_cache_size(1024 * 1024)
                    .create(path)
                    .map_err(error)?,
            )))
        })
        .await
    }
    pub async fn operation<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Database) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let db = self.0.clone();
        blocking(move || f(&db)).await
    }
    pub async fn verify_candidate(&self) -> io::Result<(u64, u64, bool)> {
        let state = self.state().await?;
        if state != (4, 20, true) {
            return Err(io::Error::other("wrong candidate cardinality/state"));
        }
        // bounded: four expected fixture names; Some(0) must never alias default None.
        for (name, slot, count) in [
            ((0, 0), 0, 4),
            ((1, 7), 1, 8),
            ((1, 0), 2, 8),
            ((1, 9), 3, 0),
        ] {
            self.operation(move |db| {
                let tx = db.begin_read().map_err(error)?;
                let actual = tx
                    .open_table(NAMES)
                    .map_err(error)?
                    .get(name)
                    .map_err(error)?
                    .map(|v| v.value());
                let total = tx
                    .open_table(COUNTS)
                    .map_err(error)?
                    .get(slot)
                    .map_err(error)?
                    .map(|v| v.value());
                if actual != Some(slot) || total != Some(count) {
                    return Err(io::Error::other("wrong exact name/count"));
                }
                Ok(())
            })
            .await?;
            for subject in 0..count {
                self.operation(move |db| {
                    let tx = db.begin_read().map_err(error)?;
                    let found = tx
                        .open_table(MEMBERS)
                        .map_err(error)?
                        .get((slot, subject, 100, 200))
                        .map_err(error)?
                        .is_some();
                    if !found {
                        return Err(io::Error::other("wrong exact native member"));
                    }
                    Ok(())
                })
                .await?;
            }
        }
        Ok(state)
    }
    pub async fn state(&self) -> io::Result<(u64, u64, bool)> {
        self.operation(|db| {
            let tx = db.begin_read().map_err(error)?;
            let names = tx.open_table(NAMES).map_err(error)?.len().map_err(error)?;
            let triples = tx
                .open_table(MEMBERS)
                .map_err(error)?
                .len()
                .map_err(error)?;
            let sealed = tx
                .open_table(META)
                .map_err(error)?
                .get(1)
                .map_err(error)?
                .is_some_and(|v| v.value() == 1);
            Ok((names, triples, sealed))
        })
        .await
    }
}
