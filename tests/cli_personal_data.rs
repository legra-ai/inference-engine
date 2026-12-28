//! Personal data in the metadata that the run writes itself is a note in the
//! quality report and a line on stderr, which names its kind and never its value.
#![cfg(all(feature = "cli", unix))]
mod path_support;
use path_support::{Doc, Repo, Run};
use std::{fs, path::Path};

const SH: &str = "http://www.w3.org/ns/shacl#";
const ISSUE: &str = "https://ekgf.org/ontology/data-quality#UndeclaredPersonalData";
const NOTE: &str = "<https://ekgf.org/ontology/data-quality#Note>";
const TRIPLE: &str = "<urn:a> <urn:p> <urn:b> .\n";
const MARK: &str = "<urn:ds> <https://ekgf.github.io/dprod/informationSensitivityClassification> <urn:internal> .\n";

/// The messages of the notes about personal data, after checking their form.
fn warnings(doc: &Doc) -> Vec<String> {
    let results: Vec<_> = doc
        .quads
        .iter()
        .filter(|q| q.object.to_string() == format!("<{ISSUE}>"))
        .map(|q| oxrdf::Term::from(q.subject.into_owned()))
        .collect();
    results
        .iter()
        .map(|result| {
            assert!(
                doc.objects(result, &format!("{SH}resultSeverity"))
                    .is_empty()
            );
            let class = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
            assert_eq!(doc.object(result, class).to_string(), NOTE);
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
fn an_account_folder_in_the_full_record_is_a_warning() {
    // A clone of a folder below a home folder, which `full` states verbatim.
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let repo = Repo::new(dir.path(), home.path());
    repo.remote("/home/alice/repo.git");
    let path = repo.commit("a.ttl", TRIPLE);
    let full = run(home.path(), &["--record-paths"], &path);
    let messages = warnings(&full);
    assert_eq!(
        messages,
        ["The metadata holds a local account name in a path."]
    );
    assert!(full.text.contains("\"/home/alice/repo.git\""));
    // The metadata is not the data, which has no mistake.
    assert!(conforms(&full).starts_with("\"true\""));
    let strict = ["check", "--conformance-disallows", "any", "--record-paths"];
    for args in [
        &strict[..],
        &["--record-paths", "--quiet"],
        &["--record-paths"],
    ] {
        let output = Run::checked(home.path())
            .args(args)
            .arg_path(&path)
            .output();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{errors}");
        let told = "the metadata of this run holds a local account name in a path: see the notes";
        assert_eq!(errors.matches(told).count(), 1, "{errors}");
        assert!(!errors.contains("alice"), "{errors}");
    }
    for args in [&[][..], &["--record-paths=hash"]] {
        let doc = run(home.path(), args, &path);
        assert!(warnings(&doc).is_empty(), "{}", doc.text);
        assert!(conforms(&doc).starts_with("\"true\""));
    }
}

#[test]
fn a_marked_dataset_has_no_warning() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let repo = Repo::new(dir.path(), home.path());
    repo.remote("/home/alice/repo.git");
    let path = repo.commit("a.ttl", &format!("{TRIPLE}{MARK}"));
    assert!(warnings(&run(home.path(), &["--record-paths"], &path)).is_empty());
    let dpv = "<urn:ds> <https://w3id.org/dpv#hasPersonalDataCategory> <https://w3id.org/dpv/pd#Name> .\n";
    let path = repo.commit("a.ttl", &format!("{TRIPLE}{dpv}"));
    assert!(warnings(&run(home.path(), &["--record-paths"], &path)).is_empty());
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
