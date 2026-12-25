//! Scratch files and the threads that read and write them.
//!
//! File calls block, so they run on a few dedicated threads behind a bounded
//! queue, and tasks wait for the answers without blocking a worker.
use super::{budget::Budget, volume::Volume};
use crate::engine::{Limit, settings::ScratchFiles};
use std::{
    fs::File,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};
use tokio::sync::{mpsc, oneshot};

type Job = Box<dyn FnOnce() + Send>;

/// Where rows and terms go that memory has no room for.
pub(crate) struct Disk {
    /// `None` when no directory is usable: everything then stays in memory.
    directory: Option<PathBuf>,
    volume: Option<Volume>,
    limit: u64,
    used: AtomicU64,
    peak: AtomicU64,
    /// Bytes that the system may still have in memory only, and how many of them may
    /// be there. It cannot free such pages, and under a limit it ends the process
    /// instead when a slow disk lets them pile up.
    unwritten: AtomicU64,
    most_unwritten: u64,
    jobs: OnceLock<mpsc::Sender<Job>>,
    threads: usize,
    /// Set when the disk fails for lack of space, so that later rows stay in memory.
    full: AtomicBool,
    files: AtomicUsize,
    /// The file that small runs share. They own it: it goes away with the last one.
    shared: Mutex<Weak<ScratchFile>>,
    #[cfg(test)]
    created: Mutex<Vec<Weak<ScratchFile>>>,
    /// How every write fails from now on.
    #[cfg(test)]
    fault: Mutex<Option<io::ErrorKind>>,
}
impl Disk {
    /// Files of their own that large runs can have. A process may open some hundreds,
    /// and the inputs and outputs need some too.
    const FILES: usize = 128;
    /// A shared file is not used further from this size, so that its space comes
    /// back when the runs in it are gone.
    const SHARED_BYTES: u64 = 64 << 20;

    pub fn new(files: ScratchFiles, limit: u64, budget: &Budget) -> io::Result<Self> {
        // A named directory must work. The default one is used only if it does.
        let directory = match files {
            ScratchFiles::Forbidden => None,
            ScratchFiles::In(parent) => {
                drop(tempfile::tempfile_in(&parent)?);
                Some(parent)
            }
            ScratchFiles::System => {
                let default = std::env::temp_dir();
                tempfile::tempfile_in(&default).ok().map(|_| default)
            }
        };
        Ok(Self {
            volume: directory.clone().map(Volume::new),
            directory,
            limit,
            used: AtomicU64::new(0),
            peak: AtomicU64::new(0),
            unwritten: AtomicU64::new(0),
            most_unwritten: budget.unwritten(),
            jobs: OnceLock::new(),
            threads: budget.workers().clamp(1, 8),
            full: AtomicBool::new(false),
            files: AtomicUsize::new(0),
            shared: Mutex::default(),
            #[cfg(test)]
            created: Mutex::default(),
            #[cfg(test)]
            fault: Mutex::default(),
        })
    }
    pub fn is_usable(&self) -> bool {
        self.directory.is_some() && !self.full.load(Ordering::Relaxed)
    }
    /// Write nothing more: the disk had no space.
    pub fn fill(&self) {
        self.full.store(true, Ordering::Relaxed);
    }
    /// The most bytes that the files had together.
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }
    #[cfg(test)]
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }
    /// A file without a name: it disappears with its last handle, however the
    /// process ends.
    pub async fn create(self: &Arc<Self>) -> io::Result<Arc<ScratchFile>> {
        let directory = self.directory.clone();
        let directory = directory.ok_or_else(|| io::Error::other("no scratch directory"))?;
        let file = self.run(move || tempfile::tempfile_in(directory)).await??;
        self.files.fetch_add(1, Ordering::Relaxed);
        let file = Arc::new(ScratchFile {
            file,
            length: AtomicU64::new(0),
            unwritten: AtomicU64::new(0),
            disk: self.clone(),
        });
        #[cfg(test)]
        self.created.lock().unwrap().push(Arc::downgrade(&file));
        Ok(file)
    }
    #[cfg(test)]
    pub fn break_down(&self, kind: io::ErrorKind) {
        *self.fault.lock().unwrap() = Some(kind);
    }
    #[cfg(test)]
    pub fn remove(&mut self) {
        self.directory = None;
    }
    /// Lose what is in all files, as a failing disk does.
    #[cfg(test)]
    pub fn lose(&self) {
        let created = self.created.lock().unwrap();
        for file in created.iter().filter_map(Weak::upgrade) {
            file.file.set_len(0).unwrap();
        }
    }
    /// The file for a run: one of its own if it is `large`, and few others are open.
    pub async fn file_for_run(self: &Arc<Self>, large: bool) -> io::Result<Arc<ScratchFile>> {
        if large && self.files.load(Ordering::Relaxed) < Self::FILES {
            return self.create().await;
        }
        let shared = || self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        let usable =
            |file: &Arc<ScratchFile>| file.length.load(Ordering::Relaxed) < Self::SHARED_BYTES;
        if let Some(file) = shared().upgrade().filter(usable) {
            return Ok(file);
        }
        // Two tasks can come here together; each file is as good as the other.
        let file = self.create().await?;
        *shared() = Arc::downgrade(&file);
        Ok(file)
    }

    fn sender(&self) -> io::Result<&mpsc::Sender<Job>> {
        if let Some(sender) = self.jobs.get() {
            return Ok(sender);
        }
        let (sender, receiver) = mpsc::channel::<Job>(64);
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..self.threads {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name("inference-engine-disk".into())
                .spawn(move || {
                    loop {
                        let next = receiver
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .blocking_recv();
                        let Some(job) = next else { break };
                        job();
                    }
                })?;
        }
        Ok(self.jobs.get_or_init(|| sender))
    }
    /// Run a blocking call on a disk thread.
    async fn run<T: Send + 'static>(
        &self,
        call: impl FnOnce() -> T + Send + 'static,
    ) -> io::Result<T> {
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move || drop(reply.send(call())));
        let stopped = || io::Error::other("the disk threads have stopped");
        self.sender()?.send(job).await.map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())
    }
    fn charge(&self, bytes: u64) -> io::Result<()> {
        let used = self.used.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let checked = if used > self.limit {
            Err(Limit::Scratch.into())
        } else {
            self.volume.as_ref().map_or(Ok(()), |v| v.written(bytes))
        };
        if checked.is_err() {
            self.used.fetch_sub(bytes, Ordering::Relaxed);
        } else {
            self.peak.fetch_max(used, Ordering::Relaxed);
        }
        checked
    }
}

/// One append-only scratch file.
pub(crate) struct ScratchFile {
    file: File,
    length: AtomicU64,
    /// Its part of what the system has in memory only.
    unwritten: AtomicU64,
    disk: Arc<Disk>,
}
impl Drop for ScratchFile {
    fn drop(&mut self) {
        let length = self.length.load(Ordering::Relaxed);
        self.disk.used.fetch_sub(length, Ordering::Relaxed);
        self.forget_unwritten();
        self.disk.files.fetch_sub(1, Ordering::Relaxed);
    }
}
impl ScratchFile {
    /// Append bytes and return their offset, for any number of writers.
    pub async fn append(
        self: &Arc<Self>,
        bytes: impl AsRef<[u8]> + Send + 'static,
    ) -> io::Result<u64> {
        let count = bytes.as_ref().len() as u64;
        #[cfg(test)]
        if let Some(kind) = *self.disk.fault.lock().unwrap() {
            return Err(kind.into());
        }
        self.disk.charge(count)?;
        let offset = self.length.fetch_add(count, Ordering::Relaxed);
        let file = self.clone();
        let written = self.disk.run(move || file.put(bytes.as_ref(), offset));
        written.await??;
        Ok(offset)
    }
    fn forget_unwritten(&self) {
        let own = self.unwritten.swap(0, Ordering::Relaxed);
        self.disk.unwritten.fetch_sub(own, Ordering::Relaxed);
    }
    fn put(&self, bytes: &[u8], offset: u64) -> io::Result<()> {
        self.write_at(bytes, offset)?;
        let count = bytes.len() as u64;
        // First the total: `forget_unwritten` never takes more from it than it has.
        let all = self.disk.unwritten.fetch_add(count, Ordering::Relaxed) + count;
        self.unwritten.fetch_add(count, Ordering::Relaxed);
        if all > self.disk.most_unwritten {
            // This is for the memory, not to keep the file: it slows the run down to
            // what the disk can take.
            self.forget_unwritten();
            self.file.sync_data()?;
        }
        Ok(())
    }
    #[cfg(unix)]
    fn write_at(&self, bytes: &[u8], offset: u64) -> io::Result<()> {
        std::os::unix::fs::FileExt::write_all_at(&self.file, bytes, offset)
    }
    #[cfg(unix)]
    fn read_at(&self, bytes: &mut [u8], offset: u64) -> io::Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(&self.file, bytes, offset)
    }
    #[cfg(windows)]
    fn write_at(&self, mut bytes: &[u8], mut offset: u64) -> io::Result<()> {
        while !bytes.is_empty() {
            let count = std::os::windows::fs::FileExt::seek_write(&self.file, bytes, offset)?;
            if count == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            bytes = &bytes[count..];
            offset += count as u64;
        }
        Ok(())
    }
    #[cfg(windows)]
    fn read_at(&self, mut bytes: &mut [u8], mut offset: u64) -> io::Result<()> {
        while !bytes.is_empty() {
            let count = std::os::windows::fs::FileExt::seek_read(&self.file, bytes, offset)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            bytes = &mut bytes[count..];
            offset += count as u64;
        }
        Ok(())
    }
    /// Read many small parts, given in the order of the file, as one task of a disk
    /// thread. They follow each other in the result.
    pub async fn read_parts(self: &Arc<Self>, parts: Vec<(u64, u32)>) -> io::Result<Vec<u8>> {
        let file = self.clone();
        self.disk.run(move || file.read_near(&parts)).await?
    }
    fn read_near(&self, parts: &[(u64, u32)]) -> io::Result<Vec<u8>> {
        /// Reading the bytes between two parts is cheaper than another call.
        const GAP: u64 = 2 * 1024;
        const MOST: u64 = 256 * 1024;
        let total: usize = parts.iter().map(|(_, length)| *length as usize).sum();
        let mut out = Vec::with_capacity(total);
        let mut buffer = Vec::new();
        let mut rest = parts;
        while let Some((first, length)) = rest.first() {
            let mut end = first + u64::from(*length);
            let near = rest[1..].iter().take_while(|(offset, length)| {
                let next = offset + u64::from(*length);
                let near = *offset <= end + GAP && next - first <= MOST;
                if near {
                    end = next;
                }
                near
            });
            let count = 1 + near.count();
            buffer.resize((end - first) as usize, 0);
            self.read_at(&mut buffer, *first)?;
            for (offset, length) in &rest[..count] {
                let start = (offset - first) as usize;
                out.extend_from_slice(&buffer[start..start + *length as usize]);
            }
            rest = &rest[count..];
        }
        Ok(out)
    }
    pub async fn read(self: &Arc<Self>, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let file = self.clone();
        let read = move || {
            let mut bytes = vec![0; length];
            file.read_at(&mut bytes, offset).map(|()| bytes)
        };
        self.disk.run(read).await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(limit: u64) -> Arc<Disk> {
        let budget = Budget::new(Some(64 << 20), None);
        Arc::new(Disk::new(ScratchFiles::System, limit, &budget).unwrap())
    }
    #[tokio::test]
    async fn parts_come_back_in_order_and_space_is_returned() {
        let disk = disk(1 << 20);
        let file = disk.create().await.unwrap();
        let bytes: Vec<u8> = (0..100_000_u32).map(|n| (n % 251) as u8).collect();
        assert_eq!(file.append(bytes.clone()).await.unwrap(), 0);
        let parts = [(5, 3), (9, 0), (10, 700), (90_000, 10_000)];
        let expected: Vec<u8> = parts
            .iter()
            .flat_map(|(at, count)| bytes[*at as usize..][..*count as usize].to_vec())
            .collect();
        assert_eq!(file.read_parts(parts.to_vec()).await.unwrap(), expected);
        assert_eq!(disk.used(), 100_000);
        disk.lose();
        let error = file.read(0, 10).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        drop(file);
        assert_eq!(disk.used(), 0);
    }
    #[tokio::test]
    async fn the_byte_limit_counts_all_files_together() {
        let disk = disk(100);
        let (a, b) = (disk.create().await.unwrap(), disk.create().await.unwrap());
        a.append(vec![0; 60]).await.unwrap();
        let error = b.append(vec![0; 60]).await.unwrap_err();
        assert_eq!(error.to_string(), "scratch byte limit exceeded");
        drop(a);
        b.append(vec![0; 60]).await.unwrap();
    }
    #[tokio::test]
    async fn small_runs_share_a_file_and_large_ones_only_when_many_are_open() {
        let disk = disk(u64::MAX);
        let one = disk.file_for_run(false).await.unwrap();
        assert!(Arc::ptr_eq(&one, &disk.file_for_run(false).await.unwrap()));
        let mut own = Vec::new();
        while disk.files.load(Ordering::Relaxed) < Disk::FILES {
            own.push(disk.file_for_run(true).await.unwrap());
        }
        assert!(own.iter().all(|file| !Arc::ptr_eq(file, &one)));
        assert!(Arc::ptr_eq(&one, &disk.file_for_run(true).await.unwrap()));
    }
    #[tokio::test]
    async fn under_a_limit_little_waits_to_be_written() {
        let mut disk = Disk::new(
            ScratchFiles::System,
            u64::MAX,
            &Budget::new(Some(64 << 20), None),
        )
        .unwrap();
        disk.most_unwritten = 3000;
        let disk = Arc::new(disk);
        let waiting = || disk.unwritten.load(Ordering::Relaxed);
        let (first, second) = (disk.create().await.unwrap(), disk.create().await.unwrap());
        for _ in 0..10 {
            first.append(vec![1; 1000]).await.unwrap();
            assert!(waiting() <= 3000);
            second.append(vec![1; 1000]).await.unwrap();
            assert!(waiting() <= 3000 + 1000);
        }
        drop((first, second));
        assert_eq!(waiting(), 0);
    }
}
