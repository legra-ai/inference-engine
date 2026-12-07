//! All redb/file primitives live behind the audited blocking-task boundary.
use redb::{Database, TableDefinition};
use std::{io, path::PathBuf, sync::Arc};
use tokio::task;
pub const NATIVE_CACHE: usize = 1024 * 1024;
pub const TERMS: TableDefinition<u64, (u8, &str)> = TableDefinition::new("terms");
pub const NESTED: TableDefinition<u64, (u64, u64, u64)> = TableDefinition::new("nested");
pub const ROWS: TableDefinition<(u64, u64), (u64, u64, u64)> = TableDefinition::new("rows");
pub const NAMES: TableDefinition<u64, ()> = TableDefinition::new("names");
#[derive(Clone)]
pub struct Db(pub Arc<Database>);
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    // Audited async boundary: redb native I/O, transactions, iteration and database close.
    task::spawn_blocking(f).await.map_err(io::Error::other)?
}
impl Db {
    pub async fn open(path: PathBuf) -> io::Result<Self> {
        blocking(move || {
            let db = Database::builder()
                .set_cache_size(NATIVE_CACHE)
                .open(path)
                .map_err(io::Error::other)?;
            Ok(Self(Arc::new(db)))
        })
        .await
    }
    pub async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Database) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let db = self.0.clone();
        blocking(move || f(&db)).await
    }
}
pub trait Key: Copy + Eq + Send + Sync + 'static {
    fn raw(self) -> u64;
    fn from_raw(value: u64) -> io::Result<Self>;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Left(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Right(pub u32);
impl Key for Left {
    fn raw(self) -> u64 {
        self.0
    }
    fn from_raw(value: u64) -> io::Result<Self> {
        Ok(Self(value))
    }
}
impl Key for Right {
    fn raw(self) -> u64 {
        u64::from(self.0)
    }
    fn from_raw(value: u64) -> io::Result<Self> {
        Ok(Self(value.try_into().map_err(io::Error::other)?))
    }
}
