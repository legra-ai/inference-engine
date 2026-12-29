//! What the tests make of a command that closes its input early.
#![cfg(feature = "cli")]
mod piped_input;
use piped_input::is_all_written;
use std::{
    io::{Error, ErrorKind},
    process::{Command, Output},
};

/// More than a pipe holds.
fn run(args: &[&str]) -> Output {
    let input = "<urn:a> <urn:p> <urn:b> .\n".repeat(100_000);
    let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
    piped_input::run(command.args(args), input.as_bytes())
}

#[test]
fn a_refused_option_is_reported_although_nothing_reads_the_input() {
    let output = run(&["--ignore-datatype", "xsd:unknown"]);
    assert_eq!(output.status.code(), Some(2));
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("xsd:unknown"), "{errors}");
}
#[test]
#[should_panic(expected = "the command succeeded without reading its input")]
fn a_command_cannot_succeed_without_reading_its_input() {
    run(&["--version"]);
}
#[test]
fn only_a_closed_pipe_is_no_error() {
    assert!(is_all_written(Ok(())));
    assert!(!is_all_written(Err(ErrorKind::BrokenPipe.into())));
}
#[test]
#[should_panic(expected = "writing the input of the command")]
fn another_error_of_the_pipe_fails() {
    is_all_written(Err(Error::other("no pipe")));
}
