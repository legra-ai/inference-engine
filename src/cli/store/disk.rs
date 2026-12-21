//! Scratch files and the threads that read and write them.
//!
//! File calls block, so they run on a few dedicated threads behind a bounded
//! queue, and tasks wait for the answers without blocking a worker.
use super::block::Codecs;
use super::budget::Budget;
use super::volume::Volume;
use std::{
    fs::File,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{mpsc, oneshot};

/// How spilled blocks are read. Only the first is meant for a product; the others
/// are here to be measured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReadMode {
    Positioned,
    Mapped,
    MappedAhead,
}
impl ReadMode {
    fn chosen() -> Self {
        match std::env::var("IE_EXPERIMENT_READ").as_deref() {
            Ok("mmap") => Self::Mapped,
            Ok("mmap-ahead") => Self::MappedAhead,
            _ => Self::Positioned,
        }
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// Where rows and terms go that memory has no room for.
pub(in crate::cli) struct Disk {
    /// `None` when no directory is usable: everything then stays in memory.
    directory: Option<PathBuf>,
    volume: Option<Volume>,
    limit: u64,
    used: AtomicU64,
    peak: AtomicU64,
    pub written: AtomicU64,
    pub read: AtomicU64,
    jobs: OnceLock<mpsc::Sender<Job>>,
    threads: usize,
    mode: ReadMode,
    /// Bytes of neighbouring blocks that one read fetches during a scan.
    pub read_bytes: usize,
    pub(super) codecs: Codecs,
    /// Set when the disk fails for lack of space, so that later rows stay in memory.
    full: Mutex<Option<String>>,
}
impl Disk {
    pub fn new(parent: Option<PathBuf>, limit: u64, budget: &Budget) -> io::Result<Self> {
        // A named directory must work. The default one is used only if it does.
        let directory = match parent {
            Some(parent) => {
                drop(tempfile::tempfile_in(&parent)?);
                Some(parent)
            }
            None => {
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
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            jobs: OnceLock::new(),
            threads: budget.workers().clamp(1, 8),
            mode: ReadMode::chosen(),
            read_bytes: budget.read_bytes(),
            codecs: Codecs::default(),
            full: Mutex::new(None),
        })
    }
    pub fn is_usable(&self) -> bool {
        self.directory.is_some()
            && self
                .full
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_none()
    }
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }
    /// A file without a name: it disappears with its last handle, however the
    /// process ends.
    pub async fn create(self: &Arc<Self>) -> io::Result<Arc<ScratchFile>> {
        let directory = self.directory.clone();
        let directory = directory.ok_or_else(|| io::Error::other("no scratch directory"))?;
        let file = self.run(move || tempfile::tempfile_in(directory)).await??;
        Ok(Arc::new(ScratchFile {
            file,
            length: AtomicU64::new(0),
            map: OnceLock::new(),
            disk: self.clone(),
        }))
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
        if used > self.limit {
            self.used.fetch_sub(bytes, Ordering::Relaxed);
            return Err(io::Error::other("scratch byte limit exceeded"));
        }
        self.peak.fetch_max(used, Ordering::Relaxed);
        self.written.fetch_add(bytes, Ordering::Relaxed);
        self.volume.as_ref().map_or(Ok(()), |v| v.written(bytes))
    }
    /// Remember that the disk is full, so that nothing more is written to it.
    pub fn fill(&self, error: &io::Error) {
        *self.full.lock().unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
    }
}

/// One append-only scratch file.
pub(in crate::cli) struct ScratchFile {
    file: File,
    length: AtomicU64,
    map: OnceLock<memmap2::Mmap>,
    pub disk: Arc<Disk>,
}
impl Drop for ScratchFile {
    fn drop(&mut self) {
        let length = self.length.load(Ordering::Relaxed);
        self.disk.used.fetch_sub(length, Ordering::Relaxed);
    }
}

/// Bytes of a file: read into memory, or a part of its mapping.
pub(in crate::cli) enum Extent {
    Read(Vec<u8>),
    Mapped(Arc<ScratchFile>, usize, usize),
}
impl Default for Extent {
    fn default() -> Self {
        Self::Read(Vec::new())
    }
}
impl std::ops::Deref for Extent {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Read(bytes) => bytes,
            Self::Mapped(file, offset, length) => file
                .map
                .get()
                .and_then(|map| map.get(*offset..offset + length))
                .unwrap_or_default(),
        }
    }
}

impl ScratchFile {
    /// Append bytes and return their offset. One writer at a time.
    pub async fn append(self: &Arc<Self>, bytes: Vec<u8>) -> io::Result<u64> {
        let count = bytes.len() as u64;
        self.disk.charge(count)?;
        let offset = self.length.fetch_add(count, Ordering::Relaxed);
        let file = self.clone();
        let written = self.disk.run(move || file.write_at(&bytes, offset));
        written.await??;
        Ok(offset)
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
    /// Map a file, with room to grow. Only the measured read modes come here.
    #[allow(unsafe_code)]
    fn map(&self) -> io::Result<&memmap2::Mmap> {
        if let Some(map) = self.map.get() {
            return Ok(map);
        }
        /// More than any scratch file of an experiment.
        const ROOM: usize = 1 << 36;
        // SAFETY: the file has no name, so no other process can open or shorten it.
        // Bytes are read only after they were written, and never change. A read error
        // of the device would still raise SIGBUS, which is one reason not to use this
        // in a product.
        let map = unsafe { memmap2::MmapOptions::new().len(ROOM).map(&self.file)? };
        Ok(self.map.get_or_init(|| map))
    }
    /// Read many small parts, given in the order of the file, as one task of a disk
    /// thread. They follow each other in the result.
    pub async fn read_parts(self: &Arc<Self>, parts: Vec<(u64, u32)>) -> io::Result<Vec<u8>> {
        /// Reading the bytes between two parts is cheaper than another call.
        const GAP: u64 = 2 * 1024;
        let total: usize = parts.iter().map(|(_, length)| *length as usize).sum();
        let file = self.clone();
        let mapped = self.disk.mode != ReadMode::Positioned;
        let read = move || {
            let mut out = Vec::with_capacity(total);
            if mapped {
                let map = file.map()?;
                for (offset, length) in &parts {
                    let start = *offset as usize;
                    out.extend_from_slice(&map[start..start + *length as usize]);
                }
                return Ok(out);
            }
            let mut buffer = Vec::new();
            let mut rest = parts.as_slice();
            while let Some((first, _)) = rest.first() {
                let mut end = *first;
                let near = rest.iter().take_while(|(offset, length)| {
                    let near =
                        *offset <= end + GAP && offset + u64::from(*length) - first <= 1 << 18;
                    if near || end == *first {
                        end = offset + u64::from(*length);
                        return true;
                    }
                    false
                });
                let count = near.count();
                buffer.resize((end - first) as usize, 0);
                file.read_at(&mut buffer, *first)?;
                let bytes = buffer.len() as u64;
                file.disk.read.fetch_add(bytes, Ordering::Relaxed);
                for (offset, length) in &rest[..count] {
                    let start = (offset - first) as usize;
                    out.extend_from_slice(&buffer[start..start + *length as usize]);
                }
                rest = &rest[count..];
            }
            Ok(out)
        };
        self.disk.run(read).await?
    }
    pub async fn read(self: &Arc<Self>, offset: u64, length: usize) -> io::Result<Extent> {
        self.disk.read.fetch_add(length as u64, Ordering::Relaxed);
        let mode = self.disk.mode;
        if mode == ReadMode::Positioned {
            let file = self.clone();
            let read = move || {
                let mut bytes = vec![0; length];
                file.read_at(&mut bytes, offset).map(|()| bytes)
            };
            return self.disk.run(read).await?.map(Extent::Read);
        }
        self.map()?;
        if mode == ReadMode::MappedAhead {
            // Fault the pages in on a disk thread, so that a worker finds them.
            let file = self.clone();
            let advise = move || {
                let map = file.map()?;
                #[cfg(target_os = "linux")]
                if map
                    .advise_range(memmap2::Advice::PopulateRead, offset as usize, length)
                    .is_ok()
                {
                    return Ok(());
                }
                #[cfg(unix)]
                map.advise_range(memmap2::Advice::WillNeed, offset as usize, length)?;
                let part = &map[offset as usize..offset as usize + length];
                std::hint::black_box(part.iter().step_by(4096).fold(0, |a, b| a ^ b));
                Ok::<_, io::Error>(())
            };
            self.disk.run(advise).await??;
        }
        Ok(Extent::Mapped(self.clone(), offset as usize, length))
    }
}
