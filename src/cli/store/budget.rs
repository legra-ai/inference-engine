//! How much memory and how many workers a run can use, and what it holds.
use std::{
    io,
    num::NonZeroUsize,
    sync::atomic::{AtomicU64, Ordering},
};

const MIB: u64 = 1 << 20;

/// The memory and processors that this process may use.
///
/// A container limit counts, not only what the machine has.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct Limits {
    pub memory: u64,
    /// Whether the limit is enforced by killing the process.
    enforced: bool,
    pub workers: NonZeroUsize,
}
impl Limits {
    pub fn detect() -> Self {
        let machine = Self::machine_memory();
        let container = Self::container_memory().filter(|bytes| *bytes < machine);
        // The standard library reads the CPU quota of cgroups v1 and v2, rounded
        // down but at least one, and the affinity mask.
        let workers = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
        Self {
            memory: container.unwrap_or(machine),
            enforced: container.is_some(),
            workers,
        }
    }
    /// The budget to plan with. An enforced limit leaves room for the program, its
    /// stacks and the allocator; a machine is shared with other programs.
    pub fn budget(self) -> u64 {
        if self.enforced {
            self.memory / 100 * 80
        } else {
            self.memory / 2
        }
    }

    #[cfg(target_os = "linux")]
    fn container_memory() -> Option<u64> {
        use std::path::Path;
        let number = |path: &Path| -> Option<u64> {
            std::fs::read_to_string(path).ok()?.trim().parse().ok()
        };
        // bounded: one line per cgroup hierarchy.
        let groups = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
        let own = |controller: &str| {
            groups.lines().find_map(|line| {
                let mut parts = line.splitn(3, ':');
                let (_, names, path) = (parts.next()?, parts.next()?, parts.next()?);
                names
                    .split(',')
                    .any(|name| name == controller)
                    .then(|| path.trim_start_matches('/').to_owned())
            })
        };
        let mut least: Option<u64> = None;
        for (root, controller, file) in [
            ("/sys/fs/cgroup", "", "memory.max"),
            ("/sys/fs/cgroup/memory", "memory", "memory.limit_in_bytes"),
        ] {
            // Every ancestor limits the group too. Inside a container the path can
            // name directories that are not mounted; the root is always read.
            let mut group = Some(Path::new(root).join(own(controller).unwrap_or_default()));
            while let Some(path) = group.filter(|path| path.starts_with(root)) {
                if let Some(limit) = number(&path.join(file)) {
                    least = Some(least.map_or(limit, |known| known.min(limit)));
                }
                group = path.parent().map(Path::to_owned);
            }
        }
        least
    }
    #[cfg(not(target_os = "linux"))]
    fn container_memory() -> Option<u64> {
        None
    }
    #[cfg(target_os = "linux")]
    fn machine_memory() -> u64 {
        let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let total = info.lines().find_map(|line| {
            let rest = line.strip_prefix("MemTotal:")?;
            rest.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()
        });
        total.map_or(1 << 30, |kib| kib * 1024)
    }
    // Prototype: `sysctl -n hw.memsize` avoids `unsafe` here. A product would use a
    // crate for this, and for Windows `GlobalMemoryStatusEx` and job objects.
    #[cfg(not(target_os = "linux"))]
    fn machine_memory() -> u64 {
        let output = std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .output();
        output
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok()?.trim().parse().ok())
            .unwrap_or(4 << 30)
    }
}

/// Counts the bytes that the store holds against its budget.
#[derive(Debug)]
pub(in crate::cli) struct Budget {
    total: u64,
    enforced: bool,
    workers: usize,
    /// Keep next to nothing in memory, so that small inputs take every path that
    /// large ones do. For tests only.
    stress: bool,
    held: AtomicU64,
    peak: AtomicU64,
    /// Bytes that the term index will need when it grows next.
    expected: AtomicU64,
}
impl Budget {
    /// What the program needs before it stores anything.
    const PROGRAM: u64 = 20 * MIB;
    /// The least that the algorithms can work with.
    const LEAST: u64 = 24 * MIB;

    pub fn new(memory: Option<u64>, workers: Option<NonZeroUsize>) -> Self {
        let limits = Limits::detect();
        let budget = memory.unwrap_or_else(|| limits.budget());
        let total = budget.saturating_sub(Self::PROGRAM).max(Self::LEAST);
        // A worker needs room of its own. With little memory, few workers that
        // each sort more rows do less work in total.
        let affordable = (total / (32 * MIB)).max(1) as usize;
        Self {
            total,
            enforced: limits.enforced && memory.is_none_or(|bytes| bytes <= limits.memory),
            workers: workers.unwrap_or(limits.workers).get().min(affordable),
            stress: std::env::var_os("IE_EXPERIMENT_STRESS").is_some(),
            held: AtomicU64::new(0),
            peak: AtomicU64::new(0),
            expected: AtomicU64::new(0),
        }
    }
    pub const fn workers(&self) -> usize {
        self.workers
    }
    /// The part for sorting, merging, parsing and output, of all workers together.
    pub const fn working(&self) -> u64 {
        self.total / 100 * 45
    }
    /// The part for rows and terms that stay in memory.
    pub const fn resident(&self) -> u64 {
        if self.stress {
            return 4096;
        }
        self.total - self.working()
    }
    /// Rows that one worker collects before it sorts them.
    pub fn sorted_rows(&self) -> usize {
        if self.stress {
            return 97;
        }
        // Sorting is in place. A quarter of the working part is for these buffers;
        // while a buffer is taken apart or grows, it takes up to twice that.
        let bytes = self.working() / 4 / self.workers as u64;
        ((bytes / size_of::<super::key::Key>() as u64) as usize).clamp(16 * 1024, 2 * 1024 * 1024)
    }
    /// Runs that one of `tasks` simultaneous merges can read at a time.
    pub fn fan_in(&self, tasks: usize) -> usize {
        if self.stress {
            return 4;
        }
        // One decoded block, and for a file the bytes of this read and the next one.
        let cursor = 64 * 1024 + 2 * self.read_bytes() as u64;
        ((self.working() / 4 / tasks as u64 / cursor) as usize).clamp(4, 64)
    }
    /// Bytes of neighbouring blocks that one read fetches during a scan.
    pub fn read_bytes(&self) -> usize {
        ((self.working() / 512) as usize).clamp(32 * 1024, 256 * 1024)
    }

    /// Bytes of parsed input that are looked up together when terms are on disk.
    pub fn group_bytes(&self) -> usize {
        (self.working() / 6) as usize
    }
    pub fn has_room(&self, bytes: u64) -> bool {
        let expected = self.expected.load(Ordering::Relaxed);
        self.held.load(Ordering::Relaxed) + expected + bytes <= self.resident() && !self.is_tight()
    }
    /// Whether the process itself, with what no counter sees, is close to a limit
    /// that kills it.
    fn is_tight(&self) -> bool {
        self.enforced
            && Self::resident_set().is_some_and(|rss| rss > (self.total + Self::PROGRAM) / 100 * 95)
    }
    /// Keep this much free for the term index.
    pub fn expect(&self, bytes: u64) {
        let bytes = if self.held() + bytes < self.resident() / 2 {
            bytes
        } else {
            0
        };
        self.expected.store(bytes, Ordering::Relaxed);
    }
    /// Whether bytes can be held beyond the resident part, for want of a disk.
    fn has_emergency_room(&self, bytes: u64) -> bool {
        let held = self.held.load(Ordering::Relaxed) + bytes;
        held <= self.total / 100 * 75
            && (!self.enforced
                || Self::resident_set().is_none_or(|rss| rss + bytes <= self.total + Self::PROGRAM))
    }
    pub fn emergency(&self, bytes: u64) -> io::Result<()> {
        if self.has_emergency_room(bytes) {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::OutOfMemory,
            MemoryExhausted {
                held: self.held.load(Ordering::Relaxed),
                total: self.total,
            },
        ))
    }
    pub fn hold(&self, bytes: u64) {
        let held = self.held.fetch_add(bytes, Ordering::Relaxed) + bytes;
        self.peak.fetch_max(held, Ordering::Relaxed);
    }
    pub fn release(&self, bytes: u64) {
        self.held.fetch_sub(bytes, Ordering::Relaxed);
    }
    pub fn held(&self) -> u64 {
        self.held.load(Ordering::Relaxed)
    }
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }
    #[cfg(target_os = "linux")]
    fn resident_set() -> Option<u64> {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = statm.split(' ').nth(1)?.parse().ok()?;
        // Overestimates on kernels with 16 or 64 KiB pages only if this is wrong;
        // those are not used for this prototype.
        Some(pages * 4096)
    }
    #[cfg(not(target_os = "linux"))]
    fn resident_set() -> Option<u64> {
        None
    }
}

/// The graph needs more memory than allowed and there is no scratch disk to use.
#[derive(Debug)]
pub(in crate::cli) struct MemoryExhausted {
    held: u64,
    total: u64,
}
impl std::fmt::Display for MemoryExhausted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "stopped before memory runs out: the graph takes {} MiB of a budget of {} MiB and no \
             scratch disk is usable; raise --max-memory or give a --scratch-dir",
            self.held / MIB,
            self.total / MIB
        )
    }
}
impl std::error::Error for MemoryExhausted {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_budget_gets_one_worker_and_keeps_its_parts_within_the_total() {
        let small = Budget::new(Some(64 * MIB), NonZeroUsize::new(16));
        assert_eq!(small.workers(), 1);
        assert!(small.working() + small.resident() <= 64 * MIB);
        let large = Budget::new(Some(64 << 30), NonZeroUsize::new(16));
        assert_eq!(large.workers(), 16);
    }
    #[test]
    fn a_limit_is_detected() {
        let limits = Limits::detect();
        assert!(limits.memory >= 64 * MIB && limits.budget() < limits.memory);
    }
}
