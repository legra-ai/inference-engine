use super::volume::Volume;
use redb::{BackendError, StorageBackend, backends::FileBackend};
use std::{fs::File, io, ops::Bound};
#[derive(Debug)]
pub(super) struct QuotaBackend {
    file: FileBackend,
    limit: u64,
    volume: Volume,
}
impl QuotaBackend {
    pub fn new(file: File, limit: u64, volume: Volume) -> Self {
        Self {
            file: FileBackend::new(file),
            limit,
            volume,
        }
    }
    fn check(&self, end: u64) -> Result<(), BackendError> {
        if end > self.limit {
            Err(io::Error::other("scratch byte limit exceeded").into())
        } else {
            Ok(())
        }
    }
}
impl StorageBackend for QuotaBackend {
    fn len(&self) -> Result<u64, BackendError> {
        self.file.len()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        self.file.read(offset, out)
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        self.check(len)?;
        let growth = len.saturating_sub(self.file.len()?);
        self.file.set_len(len)?;
        // Some file systems allocate all of it now, others when it is written.
        Ok(self.volume.written(growth)?)
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        // The scratch file is private to this process and removed with it. No run
        // ever reopens it, so nothing needs to survive a crash.
        Ok(())
    }
    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        self.check(
            offset
                .checked_add(data.len() as u64)
                .ok_or_else(|| io::Error::other("scratch offset overflow"))?,
        )?;
        self.file.write(offset, data)?;
        Ok(self.volume.written(data.len() as u64)?)
    }
    fn close(&self) -> Result<(), BackendError> {
        self.file.close()
    }
    fn try_lock_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<bool, BackendError> {
        self.file.try_lock_range(s, e)
    }
    fn try_lock_shared_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<bool, BackendError> {
        self.file.try_lock_shared_range(s, e)
    }
    fn lock_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<(), BackendError> {
        self.file.lock_range(s, e)
    }
    fn lock_shared_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<(), BackendError> {
        self.file.lock_shared_range(s, e)
    }
    fn unlock_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<(), BackendError> {
        self.file.unlock_range(s, e)
    }
    fn query_lock_range(&self, s: Bound<u64>, e: Bound<u64>) -> Result<bool, BackendError> {
        self.file.query_lock_range(s, e)
    }
}
