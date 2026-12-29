//! Runs a command that gets its input from a pipe.
use std::{
    io::{self, ErrorKind, Write},
    process::{Command, Output, Stdio},
    thread,
};

/// Runs a command to its end with some input on stdin.
///
/// A command that refuses its options ends before it reads, and one that finds an error can end
/// before it has read everything. Whether the pipe is closed before all input is in it depends
/// on the timing, so that is no error here. The test has to look at the status and the output.
///
/// # Panics
///
/// If the command succeeds although it closed its input early, or if writing fails in another
/// way.
pub fn run(command: &mut Command, input: &[u8]) -> Output {
    let command = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // The command can write more than a pipe holds before it has read everything.
    let (written, output) = thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input));
        let output = child.wait_with_output().unwrap();
        (writer.join().unwrap(), output)
    });
    assert!(
        is_all_written(written) || !output.status.success(),
        "the command succeeded without reading its input"
    );
    output
}
/// `false` if the command closed its input before everything was in the pipe.
pub fn is_all_written(written: io::Result<()>) -> bool {
    match written {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::BrokenPipe => false,
        Err(error) => panic!("writing the input of the command: {error}"),
    }
}
