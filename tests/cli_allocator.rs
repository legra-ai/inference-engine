//! The command makes the GNU C library return freed memory to the system.
//!
//! This is the only test of its process, because it looks at all memory of it.
#![cfg(all(feature = "cli", target_os = "linux", target_env = "gnu"))]
use std::{sync::mpsc, thread};

const MIB: usize = 1 << 20;

/// The memory that this process has in use, in MiB.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
    let number = line.unwrap().trim().trim_end_matches(" kB");
    number.parse::<u64>().unwrap() / 1024
}
/// Hold many blocks and free them, but for a small one at the end of the arena, which
/// keeps everything before it.
fn use_blocks(reached: &mpsc::Sender<u64>) -> Box<u8> {
    // bounded: 16 blocks.
    let blocks: Vec<_> = (0..16).map(|_| vec![1_u8; MIB]).collect();
    reached.send(resident()).unwrap();
    let last = Box::new(1_u8);
    drop(blocks);
    last
}

#[test]
fn threads_return_the_blocks_that_they_free() {
    assert_eq!(inference_engine::cli::run(vec!["--version".into()]), 0);
    // Freeing a large block makes the library keep all smaller ones, unless told.
    drop(vec![1_u8; 24 * MIB]);
    let before = resident();
    let (reached, peaks) = mpsc::channel();
    let kept: Vec<_> = thread::scope(|scope| {
        let start = || scope.spawn(|| use_blocks(&reached.clone()));
        let threads: Vec<_> = (0..8).map(|_| start()).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(peaks.try_iter().max().unwrap() >= before + 16);
    let after = resident();
    assert!(after < before + 16, "{before} MiB became {after} MiB");
    drop(kept);
}
