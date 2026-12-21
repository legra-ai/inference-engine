//! Published-codec integration through the actual native command and OS pipes.
#![cfg(feature = "cli")]
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

#[test]
fn scoped_blanks_can_be_piped_again_under_the_same_term_budget() {
    let pass = |input: &[u8]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .arg("--no-metadata")
            .args([
                "--profile",
                "rdfs-subclass",
                "--emit",
                "asserted",
                "--max-term-bytes",
                "32",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    };
    let first = pass(b"_:x <urn:p> _:x .\n");
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let second = pass(&first.stdout);
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&second.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 1);
    let oxrdf::NamedOrBlankNode::BlankNode(subject) = &rows[0].subject else {
        panic!("blank subject")
    };
    assert_eq!(rows[0].object, oxrdf::Term::BlankNode(subject.clone()));
}

#[test]
fn version_announcements_and_mixed_record_endings_preserve_term_identity() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .arg("--no-metadata")
        .args(["--profile", "rdfs-subclass", "--emit", "asserted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"VERSION \"1.2\"\r# comment\r\n<urn:a> <urn:p> \"+01\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n<urn:a> <urn:p> \"1\"^^<http://www.w3.org/2001/XMLSchema#integer> .").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&output.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].object, rows[1].object);
}

#[test]
fn document_scopes_survive_named_graphs_and_nested_directional_terms() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.nq");
    let second = directory.path().join("second.nq");
    let input = "_:x <urn:claims> <<( _:x <urn:name> \"مرحبا\"@ar--rtl )>> _:x .\n";
    std::fs::write(&first, input).unwrap();
    std::fs::write(&second, input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .arg("--no-metadata")
        .args(["--profile", "rdfs-subclass", "--emit", "asserted"])
        .arg(first)
        .arg(second)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&output.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].subject, rows[1].subject);
    for row in rows {
        let oxrdf::NamedOrBlankNode::BlankNode(subject) = row.subject else {
            panic!("blank subject")
        };
        assert_eq!(row.graph_name, oxrdf::GraphName::BlankNode(subject.clone()));
        let oxrdf::Term::Triple(triple) = row.object else {
            panic!("triple term")
        };
        assert_eq!(triple.subject, oxrdf::NamedOrBlankNode::BlankNode(subject));
        let oxrdf::Term::Literal(literal) = triple.object else {
            panic!("literal")
        };
        assert_eq!(literal.value(), "مرحبا");
        assert_eq!(literal.language(), Some("ar"));
        assert_eq!(literal.direction(), Some(oxrdf::BaseDirection::Rtl));
    }
}

#[test]
fn stalled_stdout_stops_the_input_producer_without_a_graph_sized_queue() {
    const ROWS: usize = 200_000;
    // A forced child termination cannot run its TempDir destructor. The test
    // owns the scratch parent so cleanup also covers that deliberate kill.
    let scratch = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .arg("--no-metadata")
        .args(["--profile", "rdfs-subclass", "--emit", "asserted"])
        .arg("--scratch-dir")
        .arg(scratch.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let progress = Arc::new(AtomicUsize::new(0));
    let written = progress.clone();
    let producer = std::thread::spawn(move || {
        for row in 0..ROWS {
            let record = format!("<urn:subject:{row}> <urn:p> \"{}\" .\n", "x".repeat(128));
            if input.write_all(record.as_bytes()).is_err() {
                break;
            }
            written.store(row + 1, Ordering::SeqCst);
        }
    });
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut line = Vec::new();
        let result = stdout.read_until(b'\n', &mut line);
        let _ = sender.send((result, line, stdout)); // Receiver may time out during cleanup.
    });
    let first = receiver.recv_timeout(Duration::from_secs(5));
    let active = first
        .as_ref()
        .is_ok_and(|(result, bytes, _)| result.as_ref().is_ok_and(|n| *n > 0) && !bytes.is_empty());
    let mut settled = false;
    let mut count = progress.load(Ordering::SeqCst);
    if active {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(100));
            let next = progress.load(Ordering::SeqCst);
            if next == count && count > 0 {
                settled = true;
                break;
            }
            count = next;
        }
    }
    // Always terminate and release both pipe ends before reporting a regression.
    // The process may already have exited because of the regression under test.
    let _ = child.kill();
    drop(first);
    let output = child.wait_with_output().unwrap();
    producer.join().unwrap();
    reader.join().unwrap();
    scratch.close().unwrap();
    assert!(active, "{}", String::from_utf8_lossy(&output.stderr));
    assert!(settled, "input continued while stdout was stalled");
    assert!(count < ROWS, "producer completed despite the stalled sink");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}
