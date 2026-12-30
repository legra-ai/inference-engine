//! Unix pipe defaults and explicit output buffering use the real native command.
#![cfg(feature = "cli")]
mod piped_input;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

/// Long enough for a slow machine. The first start of a new program can take seconds on macOS.
const PATIENCE: Duration = Duration::from_secs(60);

fn piped(args: &[&str], input: &[u8]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
    piped_input::run(command.args(args), input)
}

#[test]
fn bare_pipe_defaults_infer_membership_and_accept_literals() {
    let output = piped(&[], b"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> .\n<urn:Fido> <urn:name> \"Fido\" .\n");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains(
            "<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> ."
        )
    );
    assert_eq!(text.matches("<urn:Fido> <urn:name> \"Fido\" .").count(), 1);
    let rows = oxttl::NQuadsParser::new()
        .for_slice(text.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(rows.len() > 3);
}

#[test]
fn direct_output_arrives_before_stdin_eof_and_buffered_output_waits() {
    for buffered in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
        command.args(["--rules", "rdfs-subclass"]);
        if buffered {
            command.arg("--buffer-output");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || {
            let mut line = String::new();
            let mut stdout = BufReader::new(stdout);
            stdout.read_line(&mut line).unwrap();
            sender.send(line).unwrap();
            std::io::copy(&mut stdout, &mut std::io::sink()).unwrap();
        });
        input.write_all(b"<urn:a> <urn:p> <urn:b> .\n").unwrap();
        input.flush().unwrap();
        // Buffered output must not come, so that wait always takes its full time.
        let wait = if buffered {
            Duration::from_secs(3)
        } else {
            PATIENCE
        };
        let before = receiver.recv_timeout(wait);
        drop(input);
        let output = child.wait_with_output().unwrap();
        reader.join().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if buffered {
            assert!(matches!(before, Err(mpsc::RecvTimeoutError::Timeout)));
            assert_eq!(receiver.recv().unwrap(), "<urn:a> <urn:p> <urn:b> .\n");
        } else {
            assert_eq!(before.unwrap(), "<urn:a> <urn:p> <urn:b> .\n");
        }
    }
}

#[test]
fn late_input_failure_leaves_direct_prefix_but_no_buffered_bytes() {
    let input = b"<urn:a> <urn:p> <urn:b> .\nnot RDF\n";
    let direct = piped(&[], input);
    assert!(!direct.status.success());
    assert_eq!(direct.stdout, b"<urn:a> <urn:p> <urn:b> .\n");
    let buffered = piped(&["--buffer-output"], input);
    assert!(!buffered.status.success());
    assert!(buffered.stdout.is_empty());
}

#[test]
fn direct_and_buffered_modes_emit_the_same_unique_quads() {
    let input = b"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> <urn:g> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> <urn:g> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> <urn:g> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> <urn:g> .\n";
    for emit in ["all", "asserted", "inferred"] {
        let direct = piped(&["--no-metadata", "--emit", emit, "-"], input);
        let buffered = piped(&["--no-metadata", "--buffer-output", "--emit", emit], input);
        assert!(
            direct.status.success(),
            "{}",
            String::from_utf8_lossy(&direct.stderr)
        );
        assert!(
            buffered.status.success(),
            "{}",
            String::from_utf8_lossy(&buffered.stderr)
        );
        let sorted = |bytes: &[u8]| {
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
            lines.sort();
            lines
        };
        let lines = sorted(&direct.stdout);
        assert_eq!(lines, sorted(&buffered.stdout));
        assert!(lines.windows(2).all(|pair| pair[0] != pair[1]));
    }
}

#[test]
fn inferred_records_stream_before_a_later_reasoning_failure() {
    let input = b"<urn:A> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:B> .\n<urn:B> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:C> .\n";
    let direct = piped(&["--rules", "rdfs-subclass", "--max-rounds", "1"], input);
    assert!(!direct.status.success());
    assert!(
        String::from_utf8_lossy(&direct.stdout)
            .contains("<urn:A> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:C> .")
    );
    let buffered = piped(
        &[
            "--buffer-output",
            "--rules",
            "rdfs-subclass",
            "--max-rounds",
            "1",
        ],
        input,
    );
    assert!(!buffered.status.success());
    assert!(buffered.stdout.is_empty());
}

#[test]
fn direct_file_failure_keeps_a_prefix_and_buffered_failure_preserves_old_file() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("out.nt");
    for buffered in [false, true] {
        std::fs::write(&output, "previous result").unwrap();
        let mut args = vec!["--output", output.to_str().unwrap()];
        if buffered {
            args.push("--buffer-output");
        }
        let result = piped(&args, b"<urn:a> <urn:p> <urn:b> .\nnot RDF\n");
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert_eq!(
            std::fs::read_to_string(&output).unwrap(),
            if buffered {
                "previous result"
            } else {
                "<urn:a> <urn:p> <urn:b> .\n"
            }
        );
    }
}

#[test]
fn a_closed_downstream_pipe_fails_without_panicking_or_waiting_for_more_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"<urn:a> <urn:p> <urn:b> .\n").unwrap();
    input.flush().unwrap();
    let (sender, receiver) = mpsc::sync_channel(1);
    let waiter = std::thread::spawn(move || {
        sender.send(child.wait_with_output().unwrap()).unwrap();
    });
    let result = receiver.recv_timeout(PATIENCE);
    // Release stdin even on a regression so the child and waiter can terminate.
    drop(input);
    waiter.join().unwrap();
    let output = result.unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}
