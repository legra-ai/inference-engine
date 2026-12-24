//! What is known about one input after it was read to its end.
use super::{
    describe::Statements,
    file::SourceFile,
    git::GitBlobHasher,
    name::{ContentDigest, Namespace},
    vocab::{dcat, prov, raw, spdx},
};
use crate::cli::format::Format;
use oxrdf::{
    Literal, NamedNode,
    vocab::{rdf, xsd},
};
use sha2::{Digest, Sha256};
use std::io;

/// Counts and hashes the bytes of one input while they are read.
#[derive(Default)]
pub(in crate::cli) struct Fingerprint {
    hash: Sha256,
    bytes: u64,
    blob: Option<GitBlobHasher>,
}
impl Fingerprint {
    /// Also hash the bytes as Git does, for a file in a work tree.
    pub fn new(file: Option<&SourceFile>) -> Self {
        Self {
            blob: file.and_then(SourceFile::hasher),
            ..Self::default()
        }
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.bytes += bytes.len() as u64;
        if let Some(blob) = &mut self.blob {
            blob.update(bytes);
        }
    }
}

/// What is in a document.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) enum DocumentKind {
    /// Statements in one of the formats.
    Data(Format),
    /// SPARQL 1.2 RL rules.
    Rules,
}
impl DocumentKind {
    const fn media_type(self) -> &'static str {
        match self {
            Self::Data(format) => format.media_type(),
            Self::Rules => "application/sparql-rl",
        }
    }
}

/// One document that the run read.
pub(in crate::cli) struct Input {
    digest: ContentDigest,
    bytes: u64,
    kind: DocumentKind,
    file: Option<SourceFile>,
    /// The IRI that the user gave it, instead of the one from its checksum.
    named: Option<NamedNode>,
}
impl Input {
    /// Describe what was read from a file, or from stdin or a pipe.
    pub fn new(
        mut file: Option<SourceFile>,
        kind: DocumentKind,
        read: Fingerprint,
        named: Option<NamedNode>,
    ) -> io::Result<Self> {
        if let Some(file) = &mut file {
            file.finish(read.blob)?;
        }
        Ok(Self {
            digest: ContentDigest(read.hash.finalize().into()),
            bytes: read.bytes,
            kind,
            file,
            named,
        })
    }
    /// The user's IRI, or else the UUIDv8 of its checksum.
    pub fn iri(&self) -> NamedNode {
        if let Some(named) = &self.named {
            return named.clone();
        }
        Namespace::shared().iri(&format!("source/{}", self.digest))
    }
    /// State what this input is and where it came from.
    pub fn describe(&self, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let input = self.iri();
        for class in [raw::SOURCE, prov::ENTITY, dcat::DISTRIBUTION] {
            out.state(&input, rdf::TYPE, class)?;
        }
        let media_type = format!(
            "https://www.iana.org/assignments/media-types/{}",
            self.kind.media_type()
        );
        out.state(
            &input,
            dcat::MEDIA_TYPE,
            NamedNode::new_unchecked(media_type),
        )?;
        let size = Literal::new_typed_literal(self.bytes.to_string(), xsd::NON_NEGATIVE_INTEGER);
        out.state(&input, dcat::BYTE_SIZE, size)?;
        if let Some(file) = &self.file {
            file.describe(&input, out)?;
        }
        let checksum = Namespace::shared().iri(&format!("source/{}/checksum", self.digest));
        out.state(&input, spdx::CHECKSUM, checksum.clone())?;
        out.state(&checksum, rdf::TYPE, spdx::CHECKSUM_CLASS)?;
        out.state(&checksum, spdx::ALGORITHM, spdx::SHA256)?;
        let value = Literal::new_typed_literal(self.digest.to_string(), xsd::HEX_BINARY);
        out.state(&checksum, spdx::CHECKSUM_VALUE, value)
    }
}
