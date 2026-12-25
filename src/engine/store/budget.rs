//! What a run may hold in memory, and what it holds.
use super::{key::Key, limits::Limits};
use sort_governor::SortPlan;
use std::{
    fmt, io,
    num::NonZeroUsize,
    sync::atomic::{AtomicU64, Ordering},
};

const MIB: u64 = 1 << 20;

/// Counts the bytes that the store holds against its budget.
#[derive(Debug)]
pub(crate) struct Budget {
    total: u64,
    /// For rows and terms that stay in memory.
    resident: u64,
    /// Whether the system kills the process beyond the budget.
    enforced: bool,
    workers: usize,
    held: AtomicU64,
    peak: AtomicU64,
    /// Bytes that the term index will need when it grows next.
    expected: AtomicU64,
}
impl Budget {
    /// What the program needs before it stores anything.
    const PROGRAM: u64 = 20 * MIB;
    /// The least that the algorithms can work with. If less is allowed, nothing
    /// stays in memory that can be on disk.
    const LEAST: u64 = 24 * MIB;

    pub fn new(memory: Option<u64>, workers: Option<NonZeroUsize>) -> Self {
        Self::within(Limits::detect(), memory, workers)
    }
    pub(super) fn within(
        limits: Limits,
        memory: Option<u64>,
        workers: Option<NonZeroUsize>,
    ) -> Self {
        let usable = memory.unwrap_or_else(|| limits.budget());
        let usable = usable.saturating_sub(Self::PROGRAM);
        let total = usable.max(Self::LEAST);
        // A worker needs room of its own. With little memory, few workers that
        // each sort more rows do less work in total.
        let affordable = (total / (32 * MIB)).max(1) as usize;
        Self {
            total,
            resident: usable.saturating_sub(Self::working_part(total)),
            enforced: limits.enforced && memory.is_none_or(|bytes| bytes <= limits.memory),
            workers: workers.map_or(limits.workers.get().min(affordable), NonZeroUsize::get),
            held: AtomicU64::new(0),
            peak: AtomicU64::new(0),
            expected: AtomicU64::new(0),
        }
    }
    pub const fn workers(&self) -> usize {
        self.workers
    }
    const fn working_part(total: u64) -> u64 {
        total / 100 * 45
    }
    /// The part for sorting, merging, parsing and output, of all workers together.
    pub const fn working(&self) -> u64 {
        Self::working_part(self.total)
    }
    pub const fn resident(&self) -> u64 {
        self.resident
    }
    /// Rows that one worker collects before it sorts them.
    pub fn sorted_rows(&self) -> usize {
        // Sorting is in place. A quarter of the working part is for these buffers;
        // while a buffer grows, it takes up to twice that.
        let bytes = self.working() / 4 / self.workers as u64;
        ((bytes / size_of::<Key>() as u64) as usize).clamp(16 * 1024, 2 * 1024 * 1024)
    }
    /// How one of the workers sorts its rows, while the others do so too.
    pub fn plan(&self) -> SortPlan {
        // Half of the working part is for merges. A cursor has four reads at most, and
        // the rows of a block.
        let cursor = 4 * self.read_bytes() + 80 * 1024;
        let cursors = self.share() / 2 / cursor as u64;
        SortPlan::External {
            run_buffer_bytes: self.sorted_rows() * size_of::<Key>(),
            max_fan_in: cursors.clamp(4, 64) as u32,
        }
    }
    /// How all workers together sort rows that arrive on one task. Only one such sort
    /// can have full buffers at a time.
    pub fn plan_for_all(&self) -> SortPlan {
        SortPlan::External {
            run_buffer_bytes: self.sorted_rows() * size_of::<Key>() * self.workers,
            max_fan_in: 64,
        }
    }
    /// How to sort some rows beside the main work.
    pub fn small_plan(&self) -> SortPlan {
        SortPlan::External {
            run_buffer_bytes: (self.working() / 32).clamp(64 * 1024, 4 * MIB) as usize,
            max_fan_in: 64,
        }
    }
    /// Cursors of this size that all merges can have open together.
    pub fn cursors(&self, bytes: usize) -> usize {
        ((self.working() / 2 / bytes as u64) as usize).max(4)
    }
    /// The working part of one worker.
    const fn share(&self) -> u64 {
        self.working() / self.workers as u64
    }
    /// Bytes of neighbouring rows that one read fetches during a scan.
    pub fn read_bytes(&self) -> usize {
        // A worker can have more than a dozen cursors open in a join, with two reads
        // each, and about as many when it leaves out known rows.
        ((self.share() / 192) as usize).clamp(32 * 1024, 256 * 1024)
    }
    /// Written bytes that the system may keep in memory before they are on the disk.
    pub const fn unwritten(&self) -> u64 {
        // Without an enforced limit the system takes care of that itself.
        if self.enforced {
            self.total / 10
        } else {
            u64::MAX
        }
    }
    /// Encoded texts that one task reads from disk together.
    pub fn text_bytes(&self) -> usize {
        ((self.share() / 8) as usize).clamp(256 * 1024, 4 * 1024 * 1024)
    }
    /// Terms whose texts one task reads from disk together.
    pub fn texts(&self) -> usize {
        /// What the encoded chunk with the text of a term takes on disk, about.
        const TERM_BYTES: usize = 1024;
        (self.text_bytes() / TERM_BYTES).max(1)
    }
    /// Encoded bytes to collect before they are written together.
    pub fn segment_bytes(&self) -> usize {
        ((self.working() / 256) as usize).clamp(64 * 1024, 512 * 1024)
    }
    /// Bytes of parsed input that are looked up together when terms are on disk.
    pub const fn group_bytes(&self) -> usize {
        (self.working() / 6) as usize
    }

    pub fn has_room(&self, bytes: u64) -> bool {
        let expected = self.expected.load(Ordering::Relaxed);
        self.held() + expected + bytes <= self.resident && !self.is_tight()
    }
    /// Whether the process itself, with what no counter sees, is close to a limit
    /// that kills it.
    fn is_tight(&self) -> bool {
        self.enforced
            && Limits::resident_set()
                .is_some_and(|set| set > (self.total + Self::PROGRAM) / 100 * 95)
    }
    /// Keep this much free for the term index.
    pub fn expect(&self, bytes: u64) {
        let affordable = self.held() + bytes < self.resident / 2;
        let bytes = if affordable { bytes } else { 0 };
        self.expected.store(bytes, Ordering::Relaxed);
    }
    /// Whether bytes can be held beyond the resident part, for want of a disk.
    fn has_emergency_room(&self, bytes: u64) -> bool {
        let most = self.total + Self::PROGRAM;
        self.held() + bytes <= self.total / 100 * 75
            && (!self.enforced || Limits::resident_set().is_none_or(|set| set + bytes <= most))
    }
    /// Ask for bytes that have to stay in memory. The error comes before the system
    /// ends the process.
    pub fn emergency(&self, bytes: u64) -> io::Result<()> {
        if self.has_emergency_room(bytes) {
            return Ok(());
        }
        let error = MemoryExhausted {
            held: self.held(),
            total: self.total,
        };
        Err(io::Error::new(io::ErrorKind::OutOfMemory, error))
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
    #[cfg(test)]
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }
}

/// The graph needs more memory than allowed and there is no scratch disk to use.
#[derive(Debug)]
pub(crate) struct MemoryExhausted {
    held: u64,
    total: u64,
}
impl fmt::Display for MemoryExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stopped before memory runs out: the graph takes {} MiB of a budget of {} MiB and no \
             scratch disk is usable",
            self.held / MIB,
            self.total / MIB
        )
    }
}
impl std::error::Error for MemoryExhausted {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Limit;

    fn limits(memory: u64, enforced: bool) -> Limits {
        Limits {
            memory,
            enforced,
            workers: NonZeroUsize::new(16).unwrap(),
        }
    }
    #[test]
    fn a_small_budget_gets_one_worker_and_keeps_its_parts_within_the_total() {
        let small = Budget::within(limits(8 << 30, false), Some(64 * MIB), None);
        assert_eq!(small.workers(), 1);
        assert!(small.working() + small.resident() <= 64 * MIB);
        let large = Budget::within(limits(8 << 30, false), Some(64 << 30), None);
        assert_eq!(large.workers(), 16);
    }
    #[test]
    fn next_to_no_memory_keeps_nothing_resident() {
        let least = Budget::within(limits(8 << 30, false), Some(MIB), None);
        assert_eq!(least.resident(), 0);
        assert!(!least.has_room(1) && least.working() > 8 * MIB);
    }
    #[test]
    fn a_container_limit_leaves_room_and_options_override_it() {
        let detected = Budget::within(limits(512 * MIB, true), None, None);
        assert!(detected.total + Budget::PROGRAM < 512 * MIB);
        let two = NonZeroUsize::new(2);
        let chosen = Budget::within(limits(512 * MIB, true), Some(300 * MIB), two);
        assert_eq!((chosen.total, chosen.workers), (280 * MIB, 2));
    }
    #[test]
    fn memory_without_a_disk_ends_in_a_typed_error() {
        let budget = Budget::within(limits(8 << 30, false), Some(64 * MIB), None);
        budget.emergency(30 * MIB).unwrap();
        budget.hold(30 * MIB);
        let error = budget.emergency(10 * MIB).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
        assert!(error.get_ref().unwrap().is::<MemoryExhausted>());
        assert_eq!(Limit::behind(&error), Some(Limit::Memory));
        budget.release(30 * MIB);
        budget.emergency(10 * MIB).unwrap();
    }
}
