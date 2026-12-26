//! The thread that a run has for itself.
use std::thread::Builder;

/// The stack of such a thread, as large as that of a main thread on Linux and macOS. A build
/// without optimizations needs most of the 2 MiB that Rust gives a new thread, and more on
/// Windows. Only pages that are used take memory.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// A thread for a run, with this name.
pub(crate) fn for_run(name: &str) -> Builder {
    Builder::new().name(name.into()).stack_size(STACK_SIZE)
}
