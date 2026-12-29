//! Relative IRIs in Turtle and TriG resolve against a private, stable base: the
//! file's path below the deepest folder that all file inputs share.
#![cfg(all(feature = "cli", unix))]
mod path_support;
use path_support::{Repo, Run};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const ME: &str = "@prefix ex: <http://example.org/> .\n<#me> a ex:Person .\n";

fn write(path: &Path, text: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    path.to_owned()
}
fn facts(home: &Path, args: &[&str], paths: &[&Path]) -> String {
    let mut run = Run::new(home).args(["--no-metadata"]).args(args);
    for path in paths {
        run = run.arg_path(path);
    }
    String::from_utf8(run.succeed().stdout).unwrap()
}
/// The subjects of `ex:Person` statements.
fn people(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|l| l.ends_with("rdf-syntax-ns#type> <http://example.org/Person> ."))
        .map(|l| l.split(' ').next().unwrap().to_owned())
        .collect()
}

#[test]
fn a_relative_iri_outside_a_clone_resolves_against_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir.path().join("r.ttl"), ME);
    let text = facts(dir.path(), &[], &[&path]);
    assert_eq!(
        people(&text),
        BTreeSet::from(["<file:///r.ttl#me>".to_owned()])
    );
}

#[test]
fn equally_named_files_in_two_folders_have_distinct_bases() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir.path().join("a/r.ttl"), ME);
    let b = write(&dir.path().join("b c/r.ttl"), ME);
    let text = facts(dir.path(), &[], &[&a, &b]);
    let expected = ["<file:///a/r.ttl#me>", "<file:///b%20c/r.ttl#me>"];
    assert_eq!(people(&text), expected.map(str::to_owned).into());
    let parent = dir.path().canonicalize().unwrap();
    assert!(!text.contains(parent.to_str().unwrap()));
}

#[test]
fn no_two_files_share_a_base() {
    let dir = tempfile::tempdir().unwrap();
    let names = [
        "r.ttl",
        "a/r.ttl",
        "a/b/r.ttl",
        "b/r.ttl",
        "a/r.ttl",
        "é/r.ttl",
    ];
    let paths: Vec<_> = names
        .iter()
        .map(|name| write(&dir.path().join(name), ME))
        .collect();
    let link = dir.path().join("link.ttl");
    std::os::unix::fs::symlink(&paths[0], &link).unwrap();
    let mut all: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    all.push(&link);
    let text = facts(dir.path(), &[], &all);
    // The same file twice, and through a link, is one file with one base.
    assert_eq!(people(&text).len(), 5, "{text}");
}

#[test]
fn references_between_files_resolve_to_the_same_iri() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir.path().join("a.ttl"), "<#x> <urn:p> <sub/b.ttl#y> .\n");
    let b = write(
        &dir.path().join("sub/b.ttl"),
        "<#y> <urn:p> <../a.ttl#x> .\n",
    );
    let text = facts(dir.path(), &[], &[&a, &b]);
    assert!(
        text.contains("<file:///a.ttl#x> <urn:p> <file:///sub/b.ttl#y> ."),
        "{text}"
    );
    assert!(
        text.contains("<file:///sub/b.ttl#y> <urn:p> <file:///a.ttl#x> ."),
        "{text}"
    );
    // Climbing above the root stays at the root.
    let up = write(&dir.path().join("up.ttl"), "<../../x> <urn:p> <urn:o> .\n");
    assert!(facts(dir.path(), &[], &[&up]).contains("<file:///x> <urn:p> <urn:o> ."));
}

#[test]
fn an_explicit_base_in_the_file_wins() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        &dir.path().join("r.ttl"),
        "@base <http://example.org/doc> .\n<#me> <urn:p> <urn:o> .\n",
    );
    assert!(facts(dir.path(), &[], &[&path]).contains("<http://example.org/doc#me>"));
}

/// RFC 3986, 5.2.3: a reference replaces what is after the last `/` of the base, also if that
/// is `..`.
#[test]
fn a_base_can_end_in_two_dots() {
    let dir = tempfile::tempdir().unwrap();
    let text = "@base <http://e.org/a/..> .\n<x> <../y> <#z> .\n";
    let path = write(&dir.path().join("r.ttl"), text);
    let text = facts(dir.path(), &[], &[&path]);
    let expected = "<http://e.org/a/x> <http://e.org/y> <http://e.org/a/..#z> .\n";
    assert!(text.contains(expected), "{text}");
}

#[test]
fn a_clean_and_a_modified_clone_give_the_same_iris() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let repo = Repo::new(dir.path(), home.path());
    repo.remote("https://github.com/o/r.git");
    let path = repo.commit("d/r.ttl", ME);
    let clean = people(&facts(home.path(), &[], &[&path]));
    repo.write("d/r.ttl", &format!("{ME}<#you> a <urn:c> .\n"));
    let modified = people(&facts(home.path(), &[], &[&path]));
    assert_eq!(clean, modified);
    assert_eq!(clean, BTreeSet::from(["<file:///r.ttl#me>".to_owned()]));
}

#[test]
fn the_base_option_is_the_common_folder() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(&dir.path().join("a/r.ttl"), ME);
    let b = write(&dir.path().join("b/r.ttl"), ME);
    let base = ["--base", "https://example.org/data/"];
    assert_eq!(
        people(&facts(dir.path(), &base, &[&a])),
        BTreeSet::from(["<https://example.org/data/r.ttl#me>".to_owned()])
    );
    let expected = [
        "<https://example.org/data/a/r.ttl#me>",
        "<https://example.org/data/b/r.ttl#me>",
    ];
    assert_eq!(
        people(&facts(dir.path(), &base, &[&a, &b])),
        expected.map(str::to_owned).into()
    );
    let stdin = Run::new(dir.path())
        .args([
            "--no-metadata",
            "--input-format",
            "ttl",
            "--base",
            "https://example.org/data/",
        ])
        .stdin(ME.as_bytes())
        .succeed();
    assert_eq!(
        people(&String::from_utf8(stdin.stdout).unwrap()),
        BTreeSet::from(["<https://example.org/data/#me>".to_owned()])
    );
    for bad in [
        "relative/",
        "https://example.org/x#y/",
        "https://example.org/no-slash",
    ] {
        let errors = Run::new(dir.path())
            .args(["--base", bad])
            .arg_path(&a)
            .fail();
        assert!(errors.contains("--base"), "{bad}: {errors}");
    }
}

#[test]
fn full_records_keep_the_absolute_path_as_base() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir.path().join("r.ttl"), ME);
    let url = url::Url::from_file_path(path.canonicalize().unwrap()).unwrap();
    let text = facts(dir.path(), &["--record-paths"], &[&path]);
    assert_eq!(people(&text), BTreeSet::from([format!("<{url}#me>")]));
}

#[test]
fn inputs_inside_and_outside_a_home_show_no_account_name() {
    let outside = tempfile::tempdir().unwrap();
    // Below the target folder, which is in the home folder on a workstation.
    let inside = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let a = write(&outside.path().join("x/a.ttl"), ME);
    let r = write(&inside.path().join("r.ttl"), ME);
    let text = facts(outside.path(), &[], &[&a, &r]);
    let home = std::env::var("HOME").unwrap();
    let home_canonical = Path::new(&home).canonicalize().unwrap();
    // A packaged crate is built outside the home folder; then both share /tmp.
    if r.canonicalize().unwrap().starts_with(&home_canonical) {
        assert_eq!(
            people(&text),
            ["<file:///1/a.ttl#me>", "<file:///2/r.ttl#me>"]
                .map(str::to_owned)
                .into()
        );
    }
    let user = Path::new(&home)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    for secret in [
        home.as_str(),
        &format!("/{user}/"),
        "/Users/",
        "/home/",
        "/private/",
    ] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
}
