//! Makes the C library of Linux give freed memory back.
//!
//! The GNU allocator maps a large block by itself, so that freeing it returns its
//! memory. But whenever such a block is freed, it raises the size from which it does
//! so, up to 32 MiB. The buffers of the workers then come from their arenas, which
//! keep what was freed. Under a limit that kills the process, that memory is lost:
//! 10 million varied triples then do not fit in 512 MiB, and otherwise take 360.
//!
//! A fixed size turns this adjustment off. There is no safe interface for it: the
//! alternatives are an environment variable, which must be set before the process
//! starts, and another allocator, which used more memory rather than less.

/// The size from which a block is mapped by itself. The buffers and segments of the
/// store are larger, and what it allocates often is smaller.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MAPPED: libc::c_int = 64 * 1024;

/// Give the memory of blocks of 64 KiB and more back as soon as they are freed.
///
/// This holds for the whole process, and from now on.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[expect(unsafe_code, reason = "the C library has no other interface")]
pub(super) fn return_freed_memory() {
    // SAFETY: the call takes two integers and no pointer, and any size is valid. It
    // stores one word under the lock of the allocator. Threads that allocate at the
    // same time read that word without the lock, but the allocator itself also
    // changes it so, each time that it raises the size. They see the old size or the
    // new one, and both are right.
    unsafe {
        // If this fails, the process takes more memory and is otherwise the same.
        libc::mallopt(libc::M_MMAP_THRESHOLD, MAPPED);
    }
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(super) const fn return_freed_memory() {}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;

    fn resident() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
        let number = line.unwrap().trim().trim_end_matches(" kB");
        number.parse::<u64>().unwrap() / 1024
    }
    /// Freeing the first block used to raise the size for all later ones.
    #[test]
    fn threads_return_the_blocks_that_they_free() {
        const BLOCK: usize = 1 << 20;
        return_freed_memory();
        drop(vec![1_u8; 24 * BLOCK]);
        let before = resident();
        let (reached, peak) = std::sync::mpsc::channel();
        let kept: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    let reached = reached.clone();
                    scope.spawn(move || {
                        let blocks: Vec<_> = (0..16).map(|_| vec![1_u8; BLOCK]).collect();
                        reached.send(resident()).unwrap();
                        // A small block at the end of an arena keeps all before it.
                        let last = Box::new(1_u8);
                        drop(blocks);
                        last
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(peak.try_iter().max().unwrap() >= before + 16);
        let after = resident();
        assert!(after < before + 16, "{before} MiB became {after} MiB");
        drop(kept);
    }
}
