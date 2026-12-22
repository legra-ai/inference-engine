//! Local paths are left out of the output, unless `--record-paths` asks for them.
#![cfg(all(feature = "cli", unix))]
mod path_support;
use oxrdfio::RdfFormat;
use path_support::{DCAT, Doc, PROV, Run, file_iri, path_digest};
use std::{fs, path::Path};

const TRIPLE: &str = "<urn:a> <urn:p> <urn:b> .\n";

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn default_output_names_no_path_user_or_working_directory() {
    // Below the target folder, whose path holds the user's home folder.
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let path = dir.path().join("export é.ttl");
    fs::write(&path, TRIPLE).unwrap();
    let canonical = path.canonicalize().unwrap();
    let home = std::env::var("HOME").unwrap();
    let user = Path::new(&home)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let cwd = std::env::current_dir().unwrap();
    let parent = canonical.parent().unwrap().to_str().unwrap().to_owned();
    for format in ["nt", "nq", "ttl", "trig"] {
        let run = Run::new(dir.path()).args(["--output-format", format]);
        let output = run.arg_path(&path).succeed();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("export é.ttl"), "{text}");
        for secret in [
            parent.as_str(),
            "<file:",
            &home,
            &user,
            cwd.to_str().unwrap(),
            "atLocation",
            "downloadURL",
        ] {
            assert!(!text.contains(secret), "{format} holds {secret}: {text}");
        }
        if let Ok(name) = std::env::var("USER") {
            assert!(!text.contains(&name), "{format} holds the user name");
        }
    }
}

#[test]
fn full_records_the_canonical_path_and_resolves_against_it() {
    let dir = folder();
    let path = dir.path().join("a b é.ttl");
    fs::write(&path, "<rel> <urn:p> <urn:b> .\n").unwrap();
    for flag in ["--record-paths", "--record-paths=full"] {
        let doc = Doc::nq(&Run::new(dir.path()).args([flag]).arg_path(&path).succeed());
        let location = doc.location().unwrap();
        assert_eq!(location.to_string(), file_iri(&path));
        assert!(location.to_string().contains("a%20b%20%C3%A9.ttl"));
        assert_eq!(doc.location_digest(&location), path_digest(&path));
        assert!(doc.download_url().is_none());
        let iri = file_iri(&path);
        let resolved = format!("{}rel>", &iri[..iri.rfind('/').unwrap() + 1]);
        assert!(doc.text.contains(&format!("{resolved} <urn:p> <urn:b> .")));
    }
}

#[test]
fn hash_records_only_the_digest_of_the_path() {
    let dir = folder();
    let path = dir.path().join("a b é.ttl");
    fs::write(&path, TRIPLE).unwrap();
    let doc = Doc::nq(
        &Run::new(dir.path())
            .args(["--record-paths=hash"])
            .arg_path(&path)
            .succeed(),
    );
    let location = doc.location().unwrap();
    assert!(location.to_string().starts_with("<urn:uuid:"), "{location}");
    assert_eq!(doc.location_digest(&location), path_digest(&path));
    let parent = path.canonicalize().unwrap();
    let parent = parent.parent().unwrap().to_str().unwrap().to_owned();
    assert!(!doc.text.contains("<file:") && !doc.text.contains(&parent));
    // The same path has the same location in every run, and in triplify.
    let again = Run::new(dir.path())
        .args(["--record-paths=hash"])
        .arg_path(&path)
        .succeed();
    assert_eq!(Doc::nq(&again).location(), Some(location));
}

#[test]
fn a_relative_iri_without_a_base_fails_and_says_how_to_resolve_it() {
    let dir = folder();
    let path = dir.path().join("relative.ttl");
    fs::write(&path, "<rel> <urn:p> <urn:b> .\n").unwrap();
    for mode in [&[][..], &["--record-paths=hash"]] {
        let errors = Run::new(dir.path()).args(mode).arg_path(&path).fail();
        assert!(
            errors.contains("relative.ttl has a relative IRI"),
            "{errors}"
        );
        assert!(errors.contains("--record-paths"), "{errors}");
    }
    // Absolute IRIs need no base.
    fs::write(&path, TRIPLE).unwrap();
    Run::new(dir.path()).arg_path(&path).succeed();
}

#[test]
fn an_invalid_mode_is_rejected() {
    let dir = folder();
    let errors = Run::new(dir.path()).args(["--record-paths=partial"]).fail();
    assert!(errors.contains("partial"), "{errors}");
}

#[test]
fn a_symbolic_link_records_the_file_it_points_to() {
    let dir = folder();
    let target = dir.path().join("target.ttl");
    fs::write(&target, TRIPLE).unwrap();
    let link = dir.path().join("link.ttl");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let doc = Doc::nq(
        &Run::new(dir.path())
            .args(["--record-paths"])
            .arg_path(&link)
            .succeed(),
    );
    assert_eq!(doc.location().unwrap().to_string(), file_iri(&target));
    let name = doc.object(&doc.file(), &format!("{}fileName", path_support::RAW));
    assert_eq!(name.to_string(), "\"target.ttl\"");
}

#[test]
fn stdin_has_no_name_or_location() {
    let dir = folder();
    let output = Run::new(dir.path())
        .args(["--record-paths"])
        .stdin(TRIPLE.as_bytes())
        .succeed();
    let doc = Doc::nq(&output);
    assert!(!doc.text.contains("atLocation") && !doc.text.contains("fileName"));
}

#[test]
fn no_distribution_leaves_the_location_out() {
    let dir = folder();
    let path = dir.path().join("a.ttl");
    fs::write(&path, TRIPLE).unwrap();
    let run = Run::new(dir.path()).args(["--record-paths", "--no-distribution"]);
    let doc = Doc::nq(&run.arg_path(&path).succeed());
    assert!(!doc.text.contains("atLocation") && !doc.text.contains("<file:"));
}

#[test]
fn every_format_holds_the_location() {
    let dir = folder();
    let path = dir.path().join("a.nt");
    fs::write(&path, TRIPLE).unwrap();
    for (name, format) in [
        ("nt", RdfFormat::NTriples),
        ("nq", RdfFormat::NQuads),
        ("ttl", RdfFormat::Turtle),
        ("trig", RdfFormat::TriG),
    ] {
        for (mode, expected) in [("full", Some(file_iri(&path))), ("hash", None)] {
            let flag = format!("--record-paths={mode}");
            let run = Run::new(dir.path()).args([flag.as_str(), "--output-format", name]);
            let doc = Doc::parse(&run.arg_path(&path).succeed(), format);
            let location = doc.location().unwrap();
            assert_eq!(doc.location_digest(&location), path_digest(&path));
            if let Some(expected) = &expected {
                assert_eq!(&location.to_string(), expected, "{name}");
            }
        }
        let run = Run::new(dir.path()).args(["--output-format", name]);
        let doc = Doc::parse(&run.arg_path(&path).succeed(), format);
        assert!(doc.location().is_none(), "{name}");
    }
}

#[test]
fn a_later_run_keeps_the_location_of_an_earlier_one() {
    let dir = folder();
    let path = dir.path().join("a.ttl");
    fs::write(&path, TRIPLE).unwrap();
    let first = Run::new(dir.path())
        .args(["--record-paths"])
        .arg_path(&path)
        .succeed();
    let first_doc = Doc::nq(&first);
    let location = first_doc.location().unwrap();
    let kept: Vec<_> = first
        .stdout
        .split(|b| *b == b'\n')
        .filter(|line| {
            let line = String::from_utf8_lossy(line);
            line.contains("atLocation") || line.contains(&location.to_string())
        })
        .map(<[u8]>::to_vec)
        .collect();
    let second = Run::new(dir.path()).stdin(&first.stdout).succeed();
    let text = String::from_utf8(second.stdout.clone()).unwrap();
    for line in kept {
        let line = String::from_utf8(line).unwrap();
        assert!(text.contains(&line), "lost {line}");
    }
    // The second run's own graph states no location.
    let earlier = first_doc
        .text
        .lines()
        .find(|l| l.contains("atLocation"))
        .unwrap();
    let graph = earlier
        .rsplit_once(' ')
        .unwrap()
        .0
        .rsplit_once(' ')
        .unwrap()
        .1;
    let own: Vec<_> = text
        .lines()
        .filter(|l| !l.ends_with(&format!("{graph} .")))
        .collect();
    assert!(
        own.iter()
            .all(|l| !l.contains(&format!("{PROV}atLocation"))),
        "{own:?}"
    );
    assert!(
        own.iter()
            .any(|l| l.contains(&format!("{DCAT}Distribution")))
    );
}
