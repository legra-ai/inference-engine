//! Unix pipe defaults and explicit output buffering use the real native command.
#![cfg(feature = "cli")]
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

fn piped(args: &[&str], input: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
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
    let rows = oxttl::NTriplesParser::new()
        .for_slice(text.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(rows.len() > 3);
}

#[test]
fn direct_output_arrives_before_stdin_eof_and_buffered_output_waits() {
    for buffered in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
        command.args(["--profile", "rdfs-subclass"]);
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
            BufReader::new(stdout).read_line(&mut line).unwrap();
            sender.send(line).unwrap();
        });
        input.write_all(b"<urn:a> <urn:p> <urn:b> .\n").unwrap();
        input.flush().unwrap();
        let before = receiver.recv_timeout(Duration::from_secs(3));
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
        let direct = piped(&["--emit", emit, "-"], input);
        let buffered = piped(&["--buffer-output", "--emit", emit], input);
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
