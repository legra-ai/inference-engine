//! Terms as the dictionary has them.
use crate::{
    engine::{
        datatypes::Mentions,
        id::TermClass,
        rdf::{BlankLabels, TermText},
    },
    entailment::LiteralDatatypes,
    shacl::Borrowed as _,
};
use iri_rfc3987::Iri;
use rdf_reasoning::RdfMappedDatatypeSet;
use rdf_structural_model::{Subject, Term};
use std::{io, num::NonZeroUsize};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;

const CONTAINER_PREFIX: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#_";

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
pub(crate) struct LiteralTerm {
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
pub(crate) struct TermLimits {
    pub text: usize,
    /// The longest lexical form that is interpreted.
    pub value: NonZeroUsize,
}
impl TermLimits {
    /// Terms of at most this many bytes.
    pub fn new(bytes: NonZeroUsize) -> Self {
        const MOST_INTERPRETED: NonZeroUsize =
            NonZeroUsize::new(XSD_NUMERIC_INTERPRETATION_MAX_BYTES).unwrap();
        Self {
            text: bytes.get(),
            value: bytes.min(MOST_INTERPRETED),
        }
    }
}
/// The dictionary form of one term: N-Triples syntax and what it is.
pub(crate) struct EncodedTerm {
    pub class: TermClass,
    pub text: String,
    pub mentions: Mentions,
    pub members: RdfMappedDatatypeSet,
}
impl EncodedTerm {
    /// An IRI of a vocabulary.
    /// The N-Triples text of a term whose blank nodes have their labels already.
    pub fn text_of(term: &Term) -> io::Result<String> {
        let limits = TermLimits {
            text: usize::MAX,
            value: NonZeroUsize::MAX,
        };
        Ok(Self::new(&term.borrowed(), BlankLabels::Kept, limits)?.text)
    }
    pub fn iri(iri: &str) -> io::Result<Self> {
        let iri = Iri::parse(iri).map_err(io::Error::other)?;
        Self::of_iri(iri, usize::MAX)
    }
    /// An IRI of a statement.
    pub fn of_iri(iri: Iri<&str>, cap: usize) -> io::Result<Self> {
        let text = TermText::of_iri(iri.as_str(), cap)?;
        Ok(Self::named(iri.as_str(), text))
    }
    fn named(iri: &str, text: TermText) -> Self {
        Self {
            class: TermClass::of_iri(iri),
            text: text.into_string(),
            mentions: Mentions::of_iri(iri),
            members: RdfMappedDatatypeSet::EMPTY,
        }
    }
    fn blank(text: TermText) -> Self {
        Self {
            class: TermClass::Blank,
            text: text.into_string(),
            mentions: Mentions::default(),
            members: RdfMappedDatatypeSet::EMPTY,
        }
    }
    /// The subject of a statement.
    pub fn of_subject(
        subject: &Subject<&str>,
        labels: BlankLabels,
        cap: usize,
    ) -> io::Result<Self> {
        let text = TermText::of_subject(subject, labels, cap)?;
        Ok(match subject {
            Subject::Iri(iri) => Self::named(iri.as_str(), text),
            Subject::BlankNode(_) => Self::blank(text),
            Subject::Extension(never) => match *never {},
        })
    }
    pub fn new(term: &Term<&str>, labels: BlankLabels, limits: TermLimits) -> io::Result<Self> {
        let text = TermText::new(term, labels, limits.text)?;
        Ok(match term {
            Term::Iri(iri) => Self::named(iri.as_str(), text),
            Term::BlankNode(_) => Self::blank(text),
            Term::Triple(_) => Self {
                class: TermClass::Triple,
                text: text.into_string(),
                mentions: Mentions::of(term),
                members: RdfMappedDatatypeSet::EMPTY,
            },
            Term::Literal(literal) => {
                let datatype = literal.metadata().datatype().as_str();
                let value = LiteralTerm::new(datatype, literal.lexical(), limits.value);
                Self {
                    class: value.class,
                    text: text.into_string(),
                    mentions: Mentions::of_iri(datatype),
                    members: value.members,
                }
            }
            Term::Extension(never) => match *never {},
        })
    }
    /// A blank node made by a closure.
    pub fn witness(label: &str) -> Self {
        Self {
            class: TermClass::Witness,
            text: format!("_:{label}"),
            mentions: Mentions::default(),
            members: RdfMappedDatatypeSet::EMPTY,
        }
    }
}
