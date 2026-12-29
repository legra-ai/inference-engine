//! What the command says when an input is longer than a limit allows.
#![cfg(feature = "cli")]
use std::{
    fs::File,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const OPTIONS: [&str; 2] = ["--max-input-bytes", "--max-document-bytes"];
const FORMATS: [&str; 4] = ["nt", "nq", "ttl", "trig"];

/// Runs the command in a folder, with a file on stdin if there is one.
fn run(folder: &Path, stdin: Option<&str>, args: &[&str]) -> Output {
    let stdin = stdin.map(|name| File::open(folder.join(name)).unwrap());
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(["--no-metadata", "--quiet"])
        .args(args)
        .stdin(stdin.map_or_else(Stdio::null, Stdio::from))
        .output()
        .unwrap()
}
fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(folder.path().join(name), text).unwrap();
    }
    folder
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// The whole message about a limit.
fn message(what: &str, option: &str, limit: usize) -> String {
    let all = match option {
        "--max-input-bytes" => " in all inputs together",
        _ => "",
    };
    format!(
        "inference-engine: {what}: more than {limit} bytes{all}, which is the limit of {option}\n"
    )
}

/// The first statement is complete, so that the cut is in the second one, or after it.
#[test]
fn an_input_that_is_cut_anywhere_names_the_limit() {
    let first = "<urn:a> <urn:p> <urn:b> .\n";
    let text = format!("{first}<urn:c> <urn:pé> \"a string é\" .\n<urn:d> <urn:p> <urn:e> .");
    assert!(!text.is_char_boundary(41) && !text.is_char_boundary(55));
    for format in FORMATS {
        let name = format!("data.{format}");
        let folder = folder(&[(&name, &text)]);
        for option in OPTIONS {
            // In an IRI, in a character of two bytes there, in a string, and in one there.
            let known = [37, 41, 50, 55];
            for limit in 1..text.len() {
                if option == OPTIONS[0] && !known.contains(&limit) {
                    continue;
                }
                let args = [option, &limit.to_string(), "--input-format", format];
                let file = run(folder.path(), None, &[&args[..], &[&name]].concat());
                assert_eq!(file.status.code(), Some(1), "{format} {limit}");
                let expected = message(&format!("reading {name}"), option, limit);
                assert_eq!(errors(&file), expected, "{format} {limit}");
                if !known.contains(&limit) {
                    continue;
                }
                let stdin = run(folder.path(), Some(&name), &args);
                let expected = message("reading standard input", option, limit);
                assert_eq!(errors(&stdin), expected, "{format} {limit}");
            }
            for limit in [text.len(), text.len() + 1] {
                let limit = limit.to_string();
                let args = [option, &limit, "--emit", "asserted", &name];
                let output = run(folder.path(), None, &args);
                assert!(output.status.success(), "{limit}: {}", errors(&output));
                assert_eq!(output.stdout.iter().filter(|b| **b == b'\n').count(), 3);
            }
        }
    }
}
/// An input that is read in several parts ends in the same way.
#[test]
fn a_long_input_names_the_limit() {
    let line = "<urn:a> <urn:p> \"some text\" .\n";
    let text = line.repeat(60_000);
    let limit = text.len() - 12;
    for format in FORMATS {
        let name = format!("data.{format}");
        let folder = folder(&[(&name, &text)]);
        let args = ["--max-document-bytes", &limit.to_string(), &name];
        let output = run(folder.path(), None, &args);
        let expected = message(&format!("reading {name}"), args[0], limit);
        assert_eq!(errors(&output), expected, "{format}");
    }
}
#[test]
fn all_inputs_together_name_the_one_that_is_too_long() {
    let line = "<urn:a> <urn:p> \"text\" .\n";
    let folder = folder(&[("a.nt", line), ("b.nt", line)]);
    let run = |option, limit: usize| {
        let limit = limit.to_string();
        run(folder.path(), None, &[option, &limit, "a.nt", "b.nt"])
    };
    let all = 2 * line.len();
    let output = run("--max-input-bytes", all - 7);
    let expected = message("reading b.nt", "--max-input-bytes", all - 7);
    assert_eq!(errors(&output), expected);
    assert!(run("--max-input-bytes", all).status.success());
    // Each input has a limit of its own.
    assert!(run("--max-document-bytes", line.len()).status.success());
}
/// A mistake before the limit is still a mistake, and one without a limit too.
#[test]
fn a_syntax_error_stays_one() {
    let folder = folder(&[(
        "a.nt",
        "<urn:a> <urn:p> \"text .\n<urn:a> <urn:p> <urn:b> .\n",
    )]);
    for args in [&["a.nt"][..], &["--max-document-bytes", "30", "a.nt"]] {
        let output = run(folder.path(), None, args);
        assert_eq!(output.status.code(), Some(1));
        let error = errors(&output);
        assert!(error.contains("the string has no closing"), "{error}");
        assert!(!error.contains("--max-"), "{error}");
    }
}
#[test]
fn files_of_rules_and_shapes_name_the_limit() {
    let data = "<urn:a> <urn:p> <urn:b> .\n";
    let rules = "RULE { ?s <urn:q> \"é\" } WHERE { ?s <urn:p> ?o }\n";
    let shapes = "<urn:s> <urn:é> \"é\" .\n";
    let folder = folder(&[("d.nt", data), ("r.srl", rules), ("s.ttl", shapes)]);
    let path = folder.path();
    let run = |limit: usize, args: &[&str]| {
        let limit = limit.to_string();
        let common = ["--max-document-bytes", &limit, "d.nt"];
        run(path, None, &[&common, args].concat())
    };
    let option = "--max-document-bytes";
    for limit in data.len()..rules.len() {
        let output = run(limit, &["--rules", "r.srl"]);
        assert_eq!(errors(&output), message("rule file r.srl", option, limit));
    }
    let output = run(rules.len(), &["--rules", "r.srl"]);
    assert!(output.status.success(), "{}", errors(&output));
    for limit in 1..shapes.len() {
        let output = run(limit, &["--shapes", "s.ttl"]);
        assert_eq!(errors(&output), message("reading s.ttl", option, limit));
    }
}
/// The longest text of rules has a limit of its own, also if it is cut inside a character.
#[test]
fn rules_that_are_too_long_say_so() {
    const LIMIT: usize = 16 << 20;
    for start in ["# ", "#  "] {
        let rules = format!("{start}{}", "é".repeat(LIMIT / 2));
        let folder = folder(&[("d.nt", ""), ("r.srl", &rules)]);
        let output = run(folder.path(), None, &["d.nt", "--rules", "r.srl"]);
        let expected = format!(
            "inference-engine: rule file r.srl: more than {LIMIT} bytes, which is the most that \
             a file of rules can have\n"
        );
        assert_eq!(errors(&output), expected);
    }
}
