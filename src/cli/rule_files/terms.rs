//! The constants of rules as terms of the data.
use crate::cli::{
    datatypes::Mentions,
    store::{EncodedTerm, TermLimits},
};
use crate::reasoning::RuleConstant;
use oxrdf::{BlankNode, NamedNode, NamedOrBlankNode, Term, Triple};
use std::{io, str::FromStr};

/// A term that a rule names.
pub(in crate::cli) struct NamedTerm(Term);
impl NamedTerm {
    /// # Errors
    /// The constant is no RDF term, such as a triple term with a literal as its subject.
    pub fn new(constant: &RuleConstant) -> io::Result<Self> {
        Ok(Self(match constant {
            RuleConstant::Iri(iri) => Self::iri(iri.as_str())?.into(),
            // The parser of N-Triples writes each language tag and `xsd:string` in one way.
            RuleConstant::Literal(_) => {
                Term::from_str(&constant.to_string()).map_err(io::Error::other)?
            }
            RuleConstant::BlankNode(label) => {
                // Labels of an input start with `input`, and those of a closure with `rdfs`.
                let label = format!("rules_{}", label.as_str().replace('#', "."));
                BlankNode::new(label).map_err(io::Error::other)?.into()
            }
            RuleConstant::Triple(parts) => {
                let [s, p, o] = parts.as_ref();
                let subject: NamedOrBlankNode = match Self::new(s)?.0 {
                    Term::NamedNode(iri) => iri.into(),
                    Term::BlankNode(blank) => blank.into(),
                    _ => return Err(Self::malformed(constant)),
                };
                let RuleConstant::Iri(predicate) = p else {
                    return Err(Self::malformed(constant));
                };
                Triple::new(subject, Self::iri(predicate.as_str())?, Self::new(o)?.0).into()
            }
        }))
    }
    fn iri(iri: &str) -> io::Result<NamedNode> {
        NamedNode::new(iri).map_err(io::Error::other)
    }
    fn malformed(constant: &RuleConstant) -> io::Error {
        io::Error::other(format!("{constant} is no triple term of RDF"))
    }
    pub fn encoded(&self, limits: TermLimits) -> io::Result<EncodedTerm> {
        EncodedTerm::new(&self.0, limits)
    }
    pub fn mentions(&self) -> Mentions {
        Mentions::of(&self.0)
    }
}
