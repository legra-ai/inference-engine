//! Runs the command on local files and reads the metadata it states about them.
#![allow(dead_code)]
use oxrdf::{Dataset, NamedNode, Term, TermRef};
use oxrdfio::{RdfFormat, RdfParser};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub const RAW: &str = "https://ekgf.org/ontology/raw#";
pub const PROV: &str = "http://www.w3.org/ns/prov#";
pub const DCAT: &str = "http://www.w3.org/ns/dcat#";
pub const SPDX: &str = "http://spdx.org/rdf/terms#";
pub const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
pub const GIT_TERMS: [&str; 5] = [
    "gitRepository",
    "gitCommit",
    "gitPath",
    "gitModified",
    "gitBlob",
];

/// A run of the command, with a home folder of its own so that the user's Git
/// configuration does not apply.
pub struct Run {
    command: Command,
    stdin: Vec<u8>,
}
impl Run {
    pub fn new(home: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
        command
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .args(["--rules", "rdfs-core", "--quiet"]);
        Self {
            command,
            stdin: Vec::new(),
        }
    }
    /// A run with the `rdfs` profile, which writes the quality report.
    pub fn checked(home: &Path) -> Self {
        Self::plain(home).args(["--quiet"])
    }
    /// A run with no arguments yet.
    pub fn plain(home: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
        command.env("HOME", home).env("GIT_CONFIG_NOSYSTEM", "1");
        Self {
            command,
            stdin: Vec::new(),
        }
    }
    pub fn args<I: AsRef<std::ffi::OsStr>>(mut self, args: impl IntoIterator<Item = I>) -> Self {
        self.command.args(args);
        self
    }
    pub fn stdin(mut self, bytes: &[u8]) -> Self {
        self.stdin = bytes.to_vec();
        self
    }
    pub fn output(mut self) -> Output {
        let mut child = self
            .command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&self.stdin).unwrap();
        child.wait_with_output().unwrap()
    }
    pub fn succeed(self) -> Output {
        let output = self.output();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        output
    }
    pub fn fail(self) -> String {
        let output = self.output();
        assert!(!output.status.success());
        String::from_utf8(output.stderr).unwrap()
    }
}

/// The quads of one output.
pub struct Doc {
    pub text: String,
    pub quads: Dataset,
}
impl Doc {
    pub fn parse(output: &Output, format: RdfFormat) -> Self {
        let text = String::from_utf8(output.stdout.clone()).unwrap();
        let quads = RdfParser::from_format(format).for_slice(&output.stdout);
        let quads = quads.collect::<Result<_, _>>().unwrap();
        Self { text, quads }
    }
    pub fn nq(output: &Output) -> Self {
        Self::parse(output, RdfFormat::NQuads)
    }
    pub fn objects(&self, subject: &Term, predicate: &str) -> Vec<Term> {
        let predicate = NamedNode::new(predicate).unwrap();
        self.quads
            .iter()
            .filter(|q| TermRef::from(q.subject) == subject.as_ref() && q.predicate == predicate)
            .map(|q| q.object.into_owned())
            .collect()
    }
    pub fn object(&self, subject: &Term, predicate: &str) -> Term {
        let mut objects = self.objects(subject, predicate);
        assert_eq!(objects.len(), 1, "{subject} {predicate}: {objects:?}");
        objects.pop().unwrap()
    }
    /// The one input file.
    pub fn file(&self) -> Term {
        let class = NamedNode::new(format!("{RAW}File")).unwrap();
        let ty = NamedNode::new(RDF_TYPE).unwrap();
        let mut files: Vec<Term> = self
            .quads
            .iter()
            .filter(|q| q.predicate == ty && q.object == class.as_ref().into())
            .map(|q| q.subject.into_owned().into())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        files.pop().unwrap()
    }
    pub fn git(&self, name: &str) -> Option<String> {
        let objects = self.objects(&self.file(), &format!("{RAW}{name}"));
        assert!(objects.len() <= 1, "{objects:?}");
        objects.first().map(Term::to_string)
    }
    pub fn has_git_terms(&self) -> bool {
        GIT_TERMS.iter().any(|name| self.git(name).is_some())
    }
    pub fn download_url(&self) -> Option<String> {
        let objects = self.objects(&self.file(), &format!("{DCAT}downloadURL"));
        objects.first().map(Term::to_string)
    }
    pub fn location(&self) -> Option<Term> {
        let mut objects = self.objects(&self.file(), &format!("{PROV}atLocation"));
        assert!(objects.len() <= 1, "{objects:?}");
        objects.pop()
    }
    /// The checksum value that a location states.
    pub fn location_digest(&self, location: &Term) -> String {
        let ty = self.object(location, RDF_TYPE);
        assert_eq!(ty.to_string(), format!("<{PROV}Location>"));
        let checksum = self.object(location, &format!("{SPDX}checksum"));
        let algorithm = self.object(&checksum, &format!("{SPDX}algorithm"));
        assert_eq!(
            algorithm.to_string(),
            format!("<{SPDX}checksumAlgorithm_sha256>")
        );
        let Term::Literal(value) = self.object(&checksum, &format!("{SPDX}checksumValue")) else {
            panic!("the checksum value is no literal");
        };
        value.value().to_owned()
    }
}

/// The SHA-256 of a canonical path, as the command computes it.
pub fn path_digest(path: &Path) -> String {
    let digest = Sha256::digest(path.canonicalize().unwrap().as_os_str().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn file_iri(path: &Path) -> String {
    let url = url::Url::from_file_path(path.canonicalize().unwrap()).unwrap();
    format!("<{url}>")
}

/// A Git work tree in a folder of its own.
pub struct Repo {
    pub dir: PathBuf,
    home: PathBuf,
}
impl Repo {
    pub fn new(dir: &Path, home: &Path) -> Self {
        let repo = Self {
            dir: dir.to_owned(),
            home: home.to_owned(),
        };
        repo.git(&["init", "-q", "-b", "trunk"]);
        repo
    }
    pub fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.dir)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
    pub fn remote(&self, url: &str) {
        self.git(&["remote", "add", "origin", url]);
    }
    /// Write a file and commit it.
    pub fn commit(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.write(relative, text);
        self.git(&["add", "--", relative]);
        self.git(&["commit", "-q", "-m", "add"]);
        path
    }
    pub fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }
    pub fn blob(&self, relative: &str) -> String {
        self.git(&["hash-object", "--", relative])
    }
}
impl Run {
    pub fn arg_path(mut self, path: &Path) -> Self {
        self.command.arg(path);
        self
    }
}
