//! Terms as the dictionary has them.
use crate::cli::{datatypes::Mentions, finding::FindingCounts, id::TermClass};
use oxrdf::Term;
use std::{
    fmt::{self, Write as _},
    io,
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
/// The dictionary form of one term: N-Triples syntax and what it is.
pub(in crate::cli) struct EncodedTerm {
    pub class: TermClass,
    pub text: String,
    pub mentions: Mentions,
}
impl EncodedTerm {
    pub fn new(term: &Term, cap: usize) -> io::Result<Self> {
        let class = match term {
            Term::NamedNode(iri) => TermClass::of_iri(iri.as_str()),
            Term::BlankNode(_) => TermClass::Blank,
            Term::Triple(_) => TermClass::Triple,
            Term::Literal(literal) => {
                TermClass::Literal(Mentions::datatype(literal.datatype().as_str()))
            }
        };
        let mut text = Capped {
            text: String::new(),
            cap,
        };
        write!(text, "{term}").map_err(|_| io::Error::other("term byte limit exceeded"))?;
        Ok(Self {
            class,
            text: text.text,
            mentions: Mentions::of(term),
        })
    }
    /// A blank node made by a closure.
    pub fn witness(label: &str) -> io::Result<Self> {
        let blank = oxrdf::BlankNode::new(label).map_err(io::Error::other)?;
        Ok(Self {
            class: TermClass::Witness,
            text: blank.to_string(),
            mentions: Mentions::default(),
        })
    }
}

/// Final counts of one successful run.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct Statistics {
    pub asserted: u64,
    pub inferred: u64,
    pub emitted: u64,
    pub omitted: u64,
    /// Inferred facts left out because they hold in every graph.
    pub hidden: u64,
    pub metadata: u64,
    pub findings: FindingCounts,
}
