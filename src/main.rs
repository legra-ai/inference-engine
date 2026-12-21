//! Native command-line entry point.

/// Make the C library return freed memory.
///
/// By default it keeps up to 8 arenas per processor, and each of them keeps what its
/// threads freed. Under a limit that kills the process, that memory is lost to the
/// store: ten million triples took 512 MiB instead of 360.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
fn configure_allocator() {
    // SAFETY: no other thread exists yet, and any value is valid for these options.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 64 * 1024);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 64 * 1024);
    }
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
const fn configure_allocator() {}

fn main() -> std::process::ExitCode {
    configure_allocator();
    std::process::ExitCode::from(inference_engine::cli::run(
        std::env::args_os().skip(1).collect(),
    ))
}
