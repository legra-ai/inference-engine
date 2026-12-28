//! The thread that a run has for itself.
use std::{pin::Pin, thread::Builder};

/// The stack of such a thread, as large as that of a main thread on Linux and macOS. A build
/// without optimizations needs most of the 2 MiB that Rust gives a new thread, and more on
/// Windows. Only pages that are used take memory.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// A thread for a run, with this name.
pub(crate) fn for_run(name: &str) -> Builder {
    Builder::new().name(name.into()).stack_size(STACK_SIZE)
}

/// A future in a box, for calls that are nested as deep as a query.
///
/// Without optimizations, a future is built in the stack frame of the function that wants it, and
/// that frame stays as long as it waits. Here it is built in a frame of its own.
#[inline(never)]
pub(crate) fn boxed<'f, F>(
    make: impl FnOnce() -> F,
) -> Pin<Box<dyn Future<Output = F::Output> + Send + 'f>>
where
    F: Future + Send + 'f,
{
    Box::pin(make())
}
