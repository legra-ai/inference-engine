//! Rules that find out whether a node expression fails.
//!
//! What such a rule concludes is no fact: its predicate is only known to the engine, which then
//! ends the run.
use crate::shacl::{EvaluationFailure, ShapeName, values::Values};
use crate::sparql_rl::{PredicatePattern, RuleElement, TermPattern, TriplePattern};
use iri_rfc3987::Iri;
use shacl_structural_model::SparqlFunction;

/// The property that says which part of an expression it is.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PartName {
    Known(&'static str),
    /// A function of the shapes graph.
    Function(Iri<String>),
}
impl PartName {
    pub fn is(&self, property: &str) -> bool {
        self.as_str() == property
    }
    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(name) => name,
            Self::Function(iri) => iri.as_str(),
        }
    }
    pub fn iri(&self) -> Iri<String> {
        match self {
            Self::Known(name) => Iri::<String>::known(name),
            Self::Function(iri) => iri.clone(),
        }
    }
}
impl From<SparqlFunction> for PartName {
    fn from(function: SparqlFunction) -> Self {
        Self::Known(function.as_iri())
    }
}
/// When an expression fails.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Check {
    /// It does if this matches.
    // bounded: by the size of one expression.
    pub elements: Vec<RuleElement>,
    pub part: PartName,
    pub failure: EvaluationFailure,
}
/// A check of a program, for messages.
#[derive(Clone, Debug)]
pub(crate) struct KnownCheck {
    pub shape: ShapeName,
    pub part: PartName,
    pub failure: EvaluationFailure,
}
/// The checks of a program, in the order of their numbers.
// bounded: `RuleLimits::rules`.
#[derive(Debug, Default)]
pub(super) struct Checks(pub Vec<KnownCheck>);

impl KnownCheck {
    /// The predicate of what every check concludes.
    pub const FAILS: &'static str = "urn:x-inference-engine:expression-fails";

    /// The subject for the check with a number.
    pub fn subject(number: usize) -> Iri<String> {
        let iri = Iri::parse_owned(format!("urn:x-inference-engine:check:{number}"));
        iri.expect("a number can be part of an IRI")
    }
}
impl Checks {
    /// Give a check a number, and say what its rule concludes for a focus node. Without one, the
    /// check itself is in its place.
    pub fn number(
        &mut self,
        owner: Values<'_>,
        check: &Check,
        focus: Option<TermPattern>,
    ) -> TriplePattern {
        let subject = TermPattern::Iri(KnownCheck::subject(self.0.len()));
        self.0.push(KnownCheck {
            shape: owner.name(),
            part: check.part.clone(),
            failure: check.failure,
        });
        TriplePattern {
            predicate: PredicatePattern::Iri(Iri::<String>::known(KnownCheck::FAILS)),
            object: focus.unwrap_or_else(|| subject.clone()),
            subject,
        }
    }
}
