//! Terms as the dictionary has them.
use crate::{
    cli::{
        datatypes::Mentions,
        finding::{Finding, FindingCounts},
        id::TermClass,
        unused::UnusedOwl,
    },
    entailment::LiteralDatatypes,
};
use oxrdf::Term;
use rdf_reasoning::RdfMappedDatatypeSet;
use std::{
    fmt::{self, Write as _},
    io,
    num::NonZeroUsize,
};

const CONTAINER_PREFIX: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#_";

/// Text that refuses to grow beyond a cap.
struct Capped {
    text: String,
    cap: usize,
}
impl fmt::Write for Capped {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        if part.len() > self.cap.saturating_sub(self.text.len()) {
            return Err(fmt::Error);
        }
        self.text.push_str(part);
        Ok(())
    }
}

impl TermClass {
    pub fn of_iri(iri: &str) -> Self {
        if iri.starts_with(CONTAINER_PREFIX) {
            Self::ContainerIri
        } else {
            Self::Iri
        }
    }
}
/// A literal, as the dictionary needs to know it.
pub(in crate::cli) struct LiteralTerm {
    pub class: TermClass,
    /// The datatypes that contain its value, of all that a map can have.
    pub members: RdfMappedDatatypeSet,
}
impl LiteralTerm {
    /// Interpret a literal. Its value is not looked at if it is longer than
    /// `maximum_bytes`.
    pub fn new(datatype: &str, lexical: &str, maximum_bytes: NonZeroUsize) -> Self {
        let Some(datatype) = Mentions::datatype(datatype) else {
            return Self {
                class: TermClass::Literal(None),
                members: RdfMappedDatatypeSet::EMPTY,
            };
        };
        let value = LiteralDatatypes::of(datatype, lexical, maximum_bytes.get());
        Self {
            class: if value.is_certain() {
                TermClass::Literal(Some(datatype))
            } else {
                TermClass::UncertainLiteral(datatype)
            },
            members: value.datatypes(),
        }
    }
}
/// How large terms may be.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct TermLimits {
    pub text: usize,
    /// The longest lexical form that is interpreted.
    pub value: NonZeroUsize,
}
/// The dictionary form of one term: N-Triples syntax and what it is.
pub(in crate::cli) struct EncodedTerm {
    pub class: TermClass,
    pub text: String,
    pub mentions: Mentions,
    pub members: RdfMappedDatatypeSet,
}
impl EncodedTerm {
    /// An IRI of a vocabulary.
    pub fn iri(iri: &str) -> io::Result<Self> {
        let node = oxrdf::NamedNode::new(iri).map_err(io::Error::other)?;
        Ok(Self {
            class: TermClass::of_iri(iri),
            text: node.to_string(),
            mentions: Mentions::of_iri(iri),
            members: RdfMappedDatatypeSet::EMPTY,
        })
    }
    pub fn new(term: &Term, limits: TermLimits) -> io::Result<Self> {
        let mut members = RdfMappedDatatypeSet::EMPTY;
        let class = match term {
            Term::NamedNode(iri) => TermClass::of_iri(iri.as_str()),
            Term::BlankNode(_) => TermClass::Blank,
            Term::Triple(_) => TermClass::Triple,
            Term::Literal(literal) => {
                let datatype = literal.datatype();
                let literal = LiteralTerm::new(datatype.as_str(), literal.value(), limits.value);
                members = literal.members;
                literal.class
            }
        };
        let mut text = Capped {
            text: String::new(),
            cap: limits.text,
        };
        write!(text, "{term}").map_err(|_| io::Error::other("term byte limit exceeded"))?;
        Ok(Self {
            class,
            text: text.text,
            mentions: Mentions::of(term),
            members,
        })
    }
    /// A blank node made by a closure.
    pub fn witness(label: &str) -> io::Result<Self> {
        let blank = oxrdf::BlankNode::new(label).map_err(io::Error::other)?;
        Ok(Self {
            class: TermClass::Witness,
            text: blank.to_string(),
            mentions: Mentions::default(),
            members: RdfMappedDatatypeSet::EMPTY,
        })
    }
}

/// Final counts of one successful run.
#[derive(Clone, Debug)]
pub(in crate::cli) struct Statistics {
    pub asserted: u64,
    pub inferred: u64,
    pub emitted: u64,
    pub omitted: u64,
    /// Inferred facts left out because they hold in every graph.
    pub hidden: u64,
    pub metadata: u64,
    pub findings: FindingCounts,
    /// The findings to show.
    // bounded: `FirstFindings::COUNT`.
    pub first_findings: Vec<Finding>,
    /// The statements of OWL that the selected rules do not use.
    pub unused: UnusedOwl,
    /// The most bytes that the scratch files had together.
    pub scratch: u64,
}
