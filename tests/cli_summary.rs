//! The first problems on stderr, without what looks like personal data.
#![cfg(feature = "cli")]
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

const INTEGER: &str = "<http://www.w3.org/2001/XMLSchema#integer>";

fn run(input: &str, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}
fn messages(input: &str, args: &[&str]) -> String {
    String::from_utf8(run(input, args).stderr).unwrap()
}
fn listed(messages: &str) -> Vec<&str> {
    let lines = messages.lines();
    lines.filter(|line| line.starts_with("- ")).collect()
}

#[test]
fn ten_findings_are_listed_and_the_others_counted() {
    let invalid = |count: usize| {
        let line = |n| format!("<urn:s{n}> <urn:p> \"x{n}\"^^{INTEGER} .\n");
        (0..count).map(line).collect::<String>()
    };
    for command in [&[][..], &["check"]] {
        let ten = messages(&invalid(10), command);
        assert_eq!(listed(&ten).len(), 10, "{ten}");
        assert!(!ten.contains(" more; "), "{ten}");
        assert!(ten.contains(&format!(
            "- Invalid literal: <urn:s0> <urn:p> \"x0\"^^{INTEGER}\n"
        )));
        let eleven = messages(&invalid(11), command);
        assert_eq!(listed(&eleven).len(), 10, "{eleven}");
        assert!(eleven.contains("and 1 more; "), "{eleven}");
        let quiet = messages(&invalid(11), &[command, &["--quiet"]].concat());
        assert!(listed(&quiet).is_empty(), "{quiet}");
        assert!(quiet.contains("11 data quality findings"), "{quiet}");
    }
}

#[test]
fn violations_come_before_warnings() {
    let digits = "1".repeat(2 << 20);
    // The warning is in the default graph, which a report has first.
    let input = format!(
        "<urn:a> <urn:p> \"{digits}\"^^{INTEGER} .\n<urn:b> <urn:p> \"x\"^^{INTEGER} <urn:g> .\n"
    );
    let messages = messages(&input, &[]);
    let lines = listed(&messages);
    assert_eq!(lines.len(), 2, "{messages}");
    assert!(lines[0].starts_with("- Invalid literal: <urn:b>"));
    assert!(lines[0].ends_with("in graph <urn:g>"));
    assert!(lines[1].starts_with("- Literal not checked: <urn:a>"));
    assert!(lines[1].len() < 300, "a long term is cut");
}

#[test]
fn what_a_statement_contradicts_is_named() {
    let messages = messages(
        "<urn:tom> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Cat> .\n\
         <urn:tom> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> .\n\
         <urn:Cat> <http://www.w3.org/2002/07/owl#disjointWith> <urn:Dog> .\n",
        &[],
    );
    let [line] = listed(&messages)[..] else {
        panic!("{messages}");
    };
    assert!(line.starts_with("- Member of classes that exclude each other: <urn:tom> "));
    assert!(line.contains(" contradicts <urn:"));
    assert!(line.contains("<urn:Cat>") && line.contains("<urn:Dog>"));
}

/// The value, the subject, or both can hold it, and in several notations.
#[test]
fn personal_data_is_withheld() {
    let secrets = [
        ("alice@example.org", "e-mail address"),
        ("/Users/alice/x.ttl", "local account name"),
        ("C:\\\\Users\\\\alice\\\\x.ttl", "local account name"),
        ("C:\\u005CUsers\\u005Calice", "local account name"),
        ("alice\\u0040example.org", "e-mail address"),
        ("say \\\"alice@example.org\\\"", "e-mail address"),
        ("https://alice:pw@example.org/", "credential in a URL"),
    ];
    for (text, kind) in secrets {
        let messages = messages(&format!("<urn:s> <urn:p> \"{text}\"^^{INTEGER} .\n"), &[]);
        assert_eq!(
            listed(&messages),
            [format!(
                "- Invalid literal: <urn:s> <urn:p> (withheld: {kind})"
            )],
            "{text}"
        );
        assert!(!messages.contains("alice"), "{messages}");
    }
    let subjects = [
        ("mailto:alice@example.org", "e-mail address"),
        ("file:///Users/alice/x.ttl", "local account name"),
    ];
    for (subject, kind) in subjects {
        let input = format!("<{subject}> <urn:p> \"x\"^^{INTEGER} .\n");
        let output = run(&input, &["check"]);
        let messages = String::from_utf8(output.stderr).unwrap();
        let expected = format!("- Invalid literal: (withheld: {kind}) <urn:p> \"x\"^^{INTEGER}");
        assert_eq!(listed(&messages), [expected]);
        // The report is output, and has the data.
        assert!(String::from_utf8(output.stdout).unwrap().contains(subject));
    }
}

#[test]
fn a_value_cannot_control_the_terminal() {
    let input = format!("<urn:s> <urn:p> \"\u{1b}[2J\u{202e}x\"^^{INTEGER} .\n");
    let messages = messages(&input, &[]);
    assert_eq!(listed(&messages).len(), 1);
    assert!(!messages.contains('\u{1b}') && !messages.contains('\u{202e}'));
}
