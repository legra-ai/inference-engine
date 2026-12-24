//! `urn:uuid:` identifiers, by the scheme of `triplify`.
//!
//! A resource has a canonical name. Its IRI is the UUIDv8 of RFC 9562, Appendix
//! B.2: the first 16 bytes of `SHA-256(namespace ‖ name)`. A run is an event and
//! has a time-ordered UUIDv7. Names below a run use its UUID as their namespace.
use super::vocab::raw;
use crate::cli::rdf::NamedNode;
use sha2::{Digest, Sha256};
use std::fmt;
use uuid::Uuid;

/// A UUID that names are resolved in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Namespace(Uuid);
impl Namespace {
    /// The namespace of inputs and software, which `triplify` uses too.
    pub fn shared() -> Self {
        Self(Self(Uuid::NAMESPACE_URL).uuid(raw::NAMESPACE.as_str()))
    }
    fn uuid(self, name: &str) -> Uuid {
        let digest = Sha256::new()
            .chain_update(self.0.as_bytes())
            .chain_update(name.as_bytes())
            .finalize();
        Uuid::new_v8(std::array::from_fn(|index| digest[index]))
    }
    pub fn iri(self, name: &str) -> NamedNode {
        urn(self.uuid(name))
    }
}
fn urn(uuid: Uuid) -> NamedNode {
    NamedNode::trusted(uuid.urn().to_string())
}

/// The identity of one run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli) struct RunId(Uuid);
impl RunId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
    /// The run that an IRI names, if it has the form of one.
    pub fn from_iri(iri: &str) -> Option<Self> {
        let uuid = iri.strip_prefix("urn:uuid:")?;
        Uuid::try_parse(uuid).ok().map(Self)
    }
    pub fn iri(self) -> NamedNode {
        urn(self.0)
    }
    /// Something that this run made.
    pub fn child(self, name: impl fmt::Display) -> NamedNode {
        Namespace(self.0).iri(&name.to_string())
    }
    /// The graph that holds the metadata of this run.
    pub fn graph(self) -> NamedNode {
        self.child("graph")
    }
}

/// SHA-256 of the bytes of one input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli) struct ContentDigest(pub [u8; 32]);
impl fmt::Display for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_match_rfc_9562_and_triplify() {
        let example = Namespace(Uuid::NAMESPACE_DNS).iri("www.example.com");
        assert_eq!(
            example.as_str(),
            "urn:uuid:5c146b14-3c52-8afd-938a-375d0df1fbf6"
        );
    }
    #[test]
    fn a_run_is_found_from_its_iri() {
        let run = RunId::new();
        assert_eq!(RunId::from_iri(run.iri().as_str()), Some(run));
        assert_ne!(run.graph(), run.child("report"));
        assert_eq!(RunId::from_iri("urn:example"), None);
    }
}
