//! Whether an output waits until it is complete.
use clap::Args;

#[derive(Args, Clone, Copy, Debug)]
pub(in crate::cli) struct Holding {
    /// Hold back stdout, pipes and devices too until the run has succeeded, as is always done for
    /// files. An error during the last copy can still leave a part of the result there.
    #[arg(long)]
    buffer_output: bool,
    /// Write to the files of -o and --metadata-output from the start, so that they can be read
    /// during the run. By default a file keeps its old content until the new one is complete, and
    /// a run that fails leaves it as it was. The new one then replaces it in one step. The complete
    /// result is copied into the file instead on Windows, if the file has other names (hard links),
    /// if its owner, group or access list cannot be kept, or if the system refuses. A full disk or
    /// an interruption during that copy leaves the file incomplete; the complete result is then in a
    /// file beside it that ends in .partial.
    #[arg(long, conflicts_with = "buffer_output")]
    direct_output: bool,
}
impl Holding {
    /// Whether even stdout waits.
    pub const fn has_all(self) -> bool {
        self.buffer_output
    }
    pub const fn is_direct(self) -> bool {
        self.direct_output
    }
}
