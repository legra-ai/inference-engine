//! A document can start with one byte order mark, in every format.
#![cfg(feature = "cli")]
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const MARK: &str = "\u{feff}";
const FACT: &str = "<http://e.org/a> <http://e.org/p> <http://e.org/b> .\n";
const OTHER: &str = "<http://e.org/c> <http://e.org/p> <http://e.org/d> .\n";
const FORMATS: [&str; 4] = ["ttl", "trig", "nt", "nq"];

fn engine() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
    command.args(["--rules", "none", "--no-metadata"]);
    command
}
/// The facts of the output, in order.
fn facts(output: Output, what: &str) -> Vec<String> {
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{what}: {error}");
    let text = String::from_utf8(output.stdout).unwrap();
    let mut facts: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    facts.sort();
    facts
}
fn written(directory: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let path = directory.join(name);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_byte_order_mark_is_skipped() {
    let directory = tempfile::tempdir().unwrap();
    for format in FORMATS {
        let path = |name: &str, text: String| {
            written(directory.path(), &format!("{name}.{format}"), &text)
        };
        let one = path("one", format!("{MARK}{FACT}"));
        let two = path("two", format!("{MARK}{OTHER}"));
        let empty = path("empty", MARK.to_owned());
        let output = engine().arg(&one).output().unwrap();
        assert_eq!(facts(output, format), [FACT], "{format}");
        // Each document has a start of its own.
        let output = engine().args([&one, &two]).output().unwrap();
        assert_eq!(facts(output, format), [FACT, OTHER], "{format}");
        let output = engine().arg(&empty).output().unwrap();
        assert!(facts(output, format).is_empty(), "{format}");
    }
}
#[test]
fn a_byte_order_mark_elsewhere_is_an_error() {
    let directory = tempfile::tempdir().unwrap();
    for format in FORMATS {
        for (name, text) in [
            ("twice", format!("{MARK}{MARK}{FACT}")),
            ("second-line", format!("{FACT}{MARK}{OTHER}")),
            ("after-a-mark", format!("{MARK}{FACT}{MARK}{OTHER}")),
        ] {
            let path = written(directory.path(), &format!("{name}.{format}"), &text);
            let output = engine().arg(path).output().unwrap();
            assert!(!output.status.success(), "{name}.{format}");
        }
    }
}
#[test]
fn a_byte_order_mark_can_arrive_in_pieces_on_stdin() {
    for format in FORMATS {
        let mut child = engine()
            .args(["--input-format", format, "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        for byte in MARK.as_bytes() {
            stdin.write_all(&[*byte]).unwrap();
            stdin.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        stdin.write_all(FACT.as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        assert_eq!(facts(output, format), [FACT], "{format}");
    }
}
