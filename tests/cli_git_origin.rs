//! The Git origin of an input file: stated with a remote others can reach, with
//! a pinned download URL on known forges, and never with credentials.
#![cfg(all(feature = "cli", unix))]
mod path_support;
use path_support::{Doc, PROV, Repo, Run};
use std::path::Path;

const FILE: &str = "d/a b é.ttl";
const ENCODED: &str = "d/a%20b%20%C3%A9.ttl";

struct Case {
    _dir: tempfile::TempDir,
    home: tempfile::TempDir,
    repo: Repo,
    path: std::path::PathBuf,
}
impl Case {
    /// A committed file with a relative IRI, in a clone with `remote`.
    fn new(remote: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let repo = Repo::new(dir.path(), home.path());
        if let Some(remote) = remote {
            repo.remote(remote);
        }
        let path = repo.commit(FILE, "<rel> <urn:p> <urn:b> .\n");
        Self {
            _dir: dir,
            home,
            repo,
            path,
        }
    }
    /// Replace the relative IRI with an absolute one, in a new commit.
    fn absolute(self) -> Self {
        self.repo.commit(FILE, "<urn:a> <urn:p> <urn:b> .\n");
        self
    }
    fn run(&self, args: &[&str]) -> Run {
        Run::new(self.home.path()).args(args).arg_path(&self.path)
    }
    fn doc(&self, args: &[&str]) -> Doc {
        Doc::nq(&self.run(args).succeed())
    }
    fn assert_origin(&self, doc: &Doc, modified: bool) {
        let quoted = |text: &str| format!("\"{text}\"");
        assert_eq!(doc.git("gitCommit"), Some(quoted(&self.repo.head())));
        assert_eq!(doc.git("gitPath"), Some(quoted(FILE)));
        let modified = format!("\"{modified}\"^^<http://www.w3.org/2001/XMLSchema#boolean>");
        assert_eq!(doc.git("gitModified"), Some(modified));
        assert_eq!(doc.git("gitBlob"), Some(quoted(&self.repo.blob(FILE))));
    }
    fn raw_url(&self) -> String {
        let head = self.repo.head();
        format!("<https://raw.githubusercontent.com/o/r/{head}/{ENCODED}>")
    }
}

#[test]
fn a_credentialed_github_remote_is_stated_without_its_credentials() {
    let case = Case::new(Some("https://user:token@github.com/o/r.git"));
    for args in [&[][..], &["--record-paths=hash"], &["--record-paths"]] {
        let doc = case.doc(args);
        assert!(!doc.text.contains("user:") && !doc.text.contains("token"));
        let remote = "https://github.com/o/r.git";
        assert_eq!(doc.git("gitRepository"), Some(format!("\"{remote}\"")));
        let derived = doc.objects(&doc.file(), &format!("{PROV}wasDerivedFrom"));
        assert_eq!(
            derived.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [format!("<{remote}>")]
        );
        case.assert_origin(&doc, false);
        assert_eq!(doc.download_url(), Some(case.raw_url()));
    }
    // Without a recorded path, relative IRIs resolve against the download URL.
    let doc = case.doc(&[]);
    let base = case.raw_url();
    let resolved = format!("{}rel>", &base[..base.rfind('/').unwrap() + 1]);
    assert!(
        doc.text.contains(&format!("{resolved} <urn:p> <urn:b> .")),
        "{}",
        doc.text
    );
}

#[test]
fn an_scp_remote_has_a_download_url() {
    let case = Case::new(Some("git@github.com:o/r.git"));
    let doc = case.doc(&[]);
    assert_eq!(
        doc.git("gitRepository"),
        Some("\"github.com:o/r.git\"".into())
    );
    assert!(!doc.text.contains("git@"));
    let derived = doc.objects(&doc.file(), &format!("{PROV}wasDerivedFrom"));
    assert!(derived.is_empty(), "{derived:?}");
    case.assert_origin(&doc, false);
    assert_eq!(doc.download_url(), Some(case.raw_url()));
}

#[test]
fn another_host_is_stated_without_a_download_url() {
    let case = Case::new(Some("https://git.example.org/team/r.git"));
    let errors = case.run(&[]).fail();
    assert!(errors.contains("a b é.ttl has a relative IRI"), "{errors}");
    let case = case.absolute();
    let doc = case.doc(&["--record-paths=hash"]);
    let remote = "https://git.example.org/team/r.git";
    assert_eq!(doc.git("gitRepository"), Some(format!("\"{remote}\"")));
    case.assert_origin(&doc, false);
    assert_eq!(doc.download_url(), None);
}

#[test]
fn a_clone_without_a_usable_remote_is_stated_only_in_full() {
    for remote in [None, Some("/some/path"), Some("file:///some/path")] {
        let case = Case::new(remote);
        assert!(case.run(&[]).fail().contains("--record-paths"));
        let case = case.absolute();
        let doc = case.doc(&["--record-paths=hash"]);
        assert!(!doc.has_git_terms(), "{remote:?}");
        assert!(!doc.text.contains("/some/path"));
        let doc = case.doc(&["--record-paths=full"]);
        case.assert_origin(&doc, false);
        assert_eq!(doc.git("gitRepository"), remote.map(|r| format!("\"{r}\"")));
        assert_eq!(doc.download_url(), None);
        let derived = doc.objects(&doc.file(), &format!("{PROV}wasDerivedFrom"));
        assert!(derived.is_empty(), "{derived:?}");
    }
}

#[test]
fn a_modified_or_untracked_file_has_no_download_url() {
    let case = Case::new(Some("https://github.com/o/r.git"));
    case.repo.write(FILE, "<urn:a> <urn:p> <urn:changed> .\n");
    let doc = case.doc(&[]);
    case.assert_origin(&doc, true);
    assert_eq!(doc.download_url(), None);
    let untracked = case.repo.write("new.ttl", "<urn:a> <urn:p> <urn:c> .\n");
    let doc = Doc::nq(&Run::new(case.home.path()).arg_path(&untracked).succeed());
    assert_eq!(doc.git("gitPath"), Some("\"new.ttl\"".into()));
    let modified = "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>";
    assert_eq!(doc.git("gitModified").as_deref(), Some(modified));
    assert_eq!(
        doc.git("gitBlob"),
        Some(format!("\"{}\"", case.repo.blob("new.ttl")))
    );
    assert_eq!(doc.download_url(), None);
    // A modified file has no base, so a relative IRI fails.
    case.repo.write(FILE, "<rel> <urn:p> <urn:changed> .\n");
    assert!(case.run(&[]).fail().contains("relative IRI"));
}

#[test]
fn a_file_outside_a_clone_has_no_origin() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.nt");
    std::fs::write(&path, "<urn:a> <urn:p> <urn:b> .\n").unwrap();
    for args in [&[][..], &["--record-paths"]] {
        let doc = Doc::nq(&Run::new(dir.path()).args(args).arg_path(&path).succeed());
        assert!(!doc.has_git_terms());
        assert_eq!(doc.download_url(), None);
    }
    assert!(!Path::new(&dir.path().join(".git")).exists());
}
