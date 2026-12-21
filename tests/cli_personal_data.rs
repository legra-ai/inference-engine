//! Personal data in the metadata that the run writes itself is a warning in the
//! quality report, which names its kind and never its value.
#![cfg(all(feature = "cli", unix))]
mod path_support;
use path_support::{Doc, Run};
use std::{fs, path::Path};

const SH: &str = "http://www.w3.org/ns/shacl#";
const CONSTRAINT: &str = "urn:inference-engine:constraint:NoPersonalData";
const TRIPLE: &str = "<urn:a> <urn:p> <urn:b> .\n";
const MARK: &str = "<urn:ds> <https://ekgf.github.io/dprod/informationSensitivityClassification> <urn:internal> .\n";

/// The messages of the personal-data results, after checking their form.
fn warnings(doc: &Doc) -> Vec<String> {
    let results: Vec<_> = doc
        .quads
        .iter()
        .filter(|q| q.object.to_string() == format!("<{CONSTRAINT}>"))
        .map(|q| oxrdf::Term::from(q.subject.into_owned()))
        .collect();
    results
        .iter()
        .map(|result| {
            let severity = doc.object(result, &format!("{SH}resultSeverity"));
            assert_eq!(severity.to_string(), format!("<{SH}Warning>"));
            assert!(doc.objects(result, &format!("{SH}value")).is_empty());
            doc.object(result, &format!("{SH}focusNode"));
            doc.object(result, &format!("{SH}resultPath"));
            let oxrdf::Term::Literal(message) = doc.object(result, &format!("{SH}resultMessage"))
            else {
                panic!("no message");
            };
            message.value().to_owned()
        })
        .collect()
}
fn conforms(doc: &Doc) -> String {
    let line = doc
        .text
        .lines()
        .find(|l| l.contains("shacl#conforms"))
        .unwrap();
    line.split(' ').nth(2).unwrap().to_owned()
}
fn run(home: &Path, args: &[&str], path: &Path) -> Doc {
    Doc::nq(&Run::checked(home).args(args).arg_path(path).succeed())
}

#[test]
fn a_full_path_with_an_account_folder_is_a_warning() {
    // Below the target folder, which is below a home folder.
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let path = dir.path().join("a.ttl");
    fs::write(&path, TRIPLE).unwrap();
    let full = run(dir.path(), &["--record-paths"], &path);
    let messages = warnings(&full);
    assert!(!messages.is_empty());
    let home = std::env::var("HOME").unwrap();
    for message in &messages {
        assert_eq!(
            message,
            "The metadata holds a local account name in a path."
        );
        assert!(!message.contains(&home));
    }
    assert_eq!(
        conforms(&full),
        "\"false\"^^<http://www.w3.org/2001/XMLSchema#boolean>"
    );
    for args in [&[][..], &["--record-paths=hash"]] {
        let doc = run(dir.path(), args, &path);
        assert!(warnings(&doc).is_empty(), "{}", doc.text);
        assert!(conforms(&doc).starts_with("\"true\""));
    }
}

#[test]
fn a_marked_dataset_has_no_warning() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let path = dir.path().join("a.ttl");
    fs::write(&path, format!("{TRIPLE}{MARK}")).unwrap();
    assert!(warnings(&run(dir.path(), &["--record-paths"], &path)).is_empty());
    let dpv = "<urn:ds> <https://w3id.org/dpv#hasPersonalDataCategory> <https://w3id.org/dpv/pd#Name> .\n";
    fs::write(&path, format!("{TRIPLE}{dpv}")).unwrap();
    assert!(warnings(&run(dir.path(), &["--record-paths"], &path)).is_empty());
}

#[test]
fn the_host_name_and_e_mail_addresses_in_file_names_are_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    let cases = [
        (format!("{host}.ttl"), "The metadata holds the host name."),
        (
            "alice@example.org.ttl".to_owned(),
            "The metadata holds an e-mail address.",
        ),
    ];
    for (name, expected) in cases {
        if name.starts_with(".") || host.is_empty() || host == "localhost" {
            continue;
        }
        let path = dir.path().join(&name);
        fs::write(&path, TRIPLE).unwrap();
        let messages = warnings(&run(dir.path(), &[], &path));
        assert!(messages.iter().any(|m| m == expected), "{messages:?}");
        for message in messages {
            assert!(!message.contains(&name) && !message.contains("alice"));
        }
    }
}

#[test]
fn data_of_the_user_is_never_checked() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ttl");
    let data = "<file:///Users/alice/x> <urn:mail> \"alice@example.org\" .\n";
    fs::write(&path, data).unwrap();
    assert!(warnings(&run(dir.path(), &[], &path)).is_empty());
}
