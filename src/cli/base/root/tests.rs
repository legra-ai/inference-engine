use super::{groups::InputRoot, segments::PathSegments};
use crate::cli::{base::option::BaseIri, metadata::PersonalData};
use std::collections::HashMap;

fn path(text: &str) -> PathSegments {
    let (drive, rest) = match text.split_once(':') {
        Some((drive, rest)) => (Some(drive.to_owned()), rest),
        None => (None, text),
    };
    let names = rest
        .split('/')
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect();
    PathSegments::new(drive, names)
}
fn bases(texts: &[&str]) -> Vec<String> {
    let files: Vec<_> = texts.iter().map(|t| path(t)).collect();
    let root = InputRoot::of_segments(files.clone());
    let base = BaseIri::file_root();
    files
        .iter()
        .map(|f| root.base_of_segments(f, &base).unwrap())
        .collect()
}

#[test]
fn a_file_outside_a_home_and_one_inside_are_numbered_groups() {
    let found = bases(&["/private/tmp/x/a.ttl", "/Users/alice/Work/r.ttl"]);
    assert_eq!(found, ["file:///1/a.ttl", "file:///2/r.ttl"]);
}

#[test]
fn two_homes_never_show_their_names() {
    let found = bases(&[
        "/Users/alice/a.ttl",
        "/Users/bob/b.ttl",
        "/home/carol/c.ttl",
    ]);
    assert_eq!(
        found,
        ["file:///1/a.ttl", "file:///2/b.ttl", "file:///3/c.ttl"]
    );
    assert_eq!(
        bases(&["/root/a.ttl", "/root/x/b.ttl"]),
        ["file:///a.ttl", "file:///x/b.ttl"]
    );
}

#[test]
fn files_in_one_home_or_top_folder_keep_their_relative_paths() {
    let found = bases(&["/Users/alice/p/a.ttl", "/Users/alice/p/sub/b.ttl"]);
    assert_eq!(found, ["file:///a.ttl", "file:///sub/b.ttl"]);
    let found = bases(&["/data/x/a.ttl", "/data/y/a.ttl"]);
    assert_eq!(found, ["file:///x/a.ttl", "file:///y/a.ttl"]);
}

#[test]
fn drives_and_a_folder_called_1_never_collide() {
    let found = bases(&["C:/Users/alice/a.ttl", "D:/data/a.ttl", "C:/data/a.ttl"]);
    assert_eq!(
        found,
        ["file:///1/a.ttl", "file:///2/a.ttl", "file:///3/a.ttl"]
    );
    let found = bases(&["/1/a.ttl", "/srv/a.ttl", "/1/b/a.ttl"]);
    assert_eq!(
        found,
        ["file:///1/a.ttl", "file:///2/a.ttl", "file:///1/b/a.ttl"]
    );
}

/// A seeded generator of path sets, for the two guarantees: no base names a
/// home folder or a folder above its group, and different files have different
/// bases.
#[test]
fn random_path_sets_keep_both_guarantees() {
    const NAMES: [&str; 10] = [
        "Users", "home", "root", "alice", "bob", "1", "2", "tmp", "a b", "é",
    ];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    for _ in 0..2000 {
        let count = 1 + next(6);
        let texts: Vec<String> = (0..count)
            .map(|_| {
                let drive = ["", "C:", "D:"][next(3)];
                let depth = 1 + next(4);
                let folders: Vec<&str> = (0..depth).map(|_| NAMES[next(NAMES.len())]).collect();
                format!("{drive}/{}/f{}.ttl", folders.join("/"), next(3))
            })
            .collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let found = bases(&refs);
        let mut seen = HashMap::new();
        for (text, base) in texts.iter().zip(&found) {
            assert!(!PersonalData::names_an_account(base), "{texts:?} -> {base}");
            let file = path(text);
            let (_, top) = file.private_top();
            let shown = base.trim_start_matches("file:///").split('/').count();
            assert!(
                shown <= file.names().len() - top.len() + 1,
                "{texts:?} -> {base}"
            );
            if let Some(other) = seen.insert(base.clone(), text.clone()) {
                assert_eq!(&other, text, "{texts:?}: two files share {base}");
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn a_windows_drive_is_read_from_the_prefix() {
    let file = PathSegments::of(std::path::Path::new(r"\\?\C:\Users\alice\r.ttl"));
    assert_eq!(file, path("C:/Users/alice/r.ttl"));
}
