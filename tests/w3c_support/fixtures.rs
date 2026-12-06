use oxrdf::{Term, Triple};
use oxttl::TurtleParser;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt::Write,
    path::{Component, Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Provenance {
    upstream_revision: String,
    sha256: BTreeMap<String, String>,
}
pub(super) struct Fixtures {
    directory: PathBuf,
    base: &'static str,
    provenance: Provenance,
}
impl Fixtures {
    pub(super) async fn open() -> Self {
        Self::suite(
            "rdf12-semantics",
            "https://w3c.github.io/rdf-tests/rdf/rdf12/rdf-semantics/",
            46,
        )
        .await
    }
    pub(super) async fn inherited() -> Self {
        Self::suite(
            "rdf11-semantics",
            "https://w3c.github.io/rdf-tests/rdf/rdf11/rdf-mt/",
            74,
        )
        .await
    }
    async fn suite(name: &str, base: &'static str, count: usize) -> Self {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        let bytes = Self::read(directory.join("provenance.json")).await;
        let provenance: Provenance =
            serde_json::from_slice(&bytes).expect("typed fixture provenance");
        assert_eq!(
            provenance.upstream_revision,
            "7b5afb91857a9c282c03d2e45d3f76485797c901"
        );
        assert_eq!(provenance.sha256.len(), count);
        Self {
            directory,
            base,
            provenance,
        }
    }
    async fn read(path: PathBuf) -> Vec<u8> {
        // bounded: immutable fixtures and provenance are capped at 64 KiB before/after read.
        assert!(
            tokio::fs::metadata(&path)
                .await
                .expect("fixture metadata")
                .len()
                <= 65_536
        );
        let bytes = tokio::fs::read(path).await.expect("fixture read");
        assert!(bytes.len() <= 65_536);
        bytes
    }
    fn path(&self, filename: &str) -> PathBuf {
        assert!(!filename.is_empty() && !filename.contains('\\'));
        assert!(
            Path::new(filename)
                .components()
                .all(|p| matches!(p, Component::Normal(_)))
        );
        self.directory.join(filename)
    }
    async fn bytes(&self, filename: &str) -> Vec<u8> {
        let bytes = Self::read(self.path(filename)).await;
        // bounded: SHA-256 has exactly 64 hexadecimal characters.
        let mut checksum = String::with_capacity(64);
        for byte in Sha256::digest(&bytes) {
            write!(checksum, "{byte:02x}").expect("hex digest");
        }
        assert_eq!(
            checksum,
            *self.provenance.sha256.get(filename).expect("pinned digest"),
            "fixture changed: {filename}"
        );
        bytes
    }
    pub(super) async fn verify_all(&self) {
        for name in self.provenance.sha256.keys() {
            self.bytes(name).await;
        }
    }
    pub(super) fn filename<'a>(&self, term: &'a Term) -> &'a str {
        let Term::NamedNode(iri) = term else {
            panic!("expected fixture IRI")
        };
        let name = iri
            .as_str()
            .strip_prefix(self.base)
            .expect("fixture outside pinned suite");
        self.path(name);
        name
    }
    pub(super) async fn parse(&self, filename: &str) -> Vec<Triple> {
        let bytes = self.bytes(filename).await;
        // bounded: at most 1024 triples per immutable fixture or manifest.
        let mut triples = Vec::new();
        let retrieval_iri = format!("{}{filename}", self.base);
        for triple in TurtleParser::new()
            .with_base_iri(retrieval_iri)
            .unwrap()
            .for_slice(&bytes)
        {
            assert!(triples.len() < 1024);
            triples.push(triple.unwrap_or_else(|e| panic!("fixture {filename}: {e}")));
        }
        triples
    }
}
