//! The `prov:Location` of an input file, when `--record-paths` asks for it.
use super::{
    local::{LocalPath, PathDigest},
    recording::PathRecording,
};
use crate::cli::metadata::{
    describe::Statements,
    name::Namespace,
    vocab::{prov, spdx},
};
use oxrdf::{
    Literal, NamedNode,
    vocab::{rdf, xsd},
};
use std::io;

/// The place of a file, named by its path or by the digest of its path, with
/// the digest as its checksum either way.
pub(in crate::cli::metadata) struct RecordedLocation {
    iri: NamedNode,
    digest: PathDigest,
}
impl RecordedLocation {
    pub fn new(path: &LocalPath, recording: PathRecording) -> io::Result<Self> {
        let digest = path.digest();
        let iri = match recording {
            PathRecording::Full => path.iri()?,
            PathRecording::Hash => Namespace::shared().iri(&format!("location/{digest}")),
        };
        Ok(Self { iri, digest })
    }
    pub fn describe(&self, input: &NamedNode, out: &mut Statements<'_, '_>) -> io::Result<()> {
        out.state(input, prov::AT_LOCATION, self.iri.clone())?;
        out.state(&self.iri, rdf::TYPE, prov::LOCATION)?;
        let name = format!("location/{}/checksum", self.digest);
        let checksum = Namespace::shared().iri(&name);
        out.state(&self.iri, spdx::CHECKSUM, checksum.clone())?;
        out.state(&checksum, rdf::TYPE, spdx::CHECKSUM_CLASS)?;
        out.state(&checksum, spdx::ALGORITHM, spdx::SHA256)?;
        let value = Literal::new_typed_literal(self.digest.to_string(), xsd::HEX_BINARY);
        out.state(&checksum, spdx::CHECKSUM_VALUE, value)
    }
}
