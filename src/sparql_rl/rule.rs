use super::{Element, MatchedGraph, RuleElement};
use crate::sparql_syntax::{Position, TermPattern, TriplePattern};
use datalog_structural_model::RuleIndex;
use iri_rfc3987::Iri;
use serde::Serialize;
use std::fmt;

/// `RULE { ... } WHERE { ... }`
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    /// Where it starts in the text.
    pub position: Position,
    /// The text that it comes from, if that has a name.
    pub source: Option<RuleSource>,
    /// Its name, if it has one.
    pub name: Option<Iri<String>>,
    /// The triples that each solution of the body gives.
    // bounded: written out in one rule.
    pub head: Vec<TriplePattern>,
    /// What its body matches.
    pub graph: MatchedGraph,
    /// The parts of its body, in order.
    // bounded: `RuleLimits::body_elements`.
    pub body: Vec<RuleElement>,
}
impl Rule {
    /// Whether the rule runs exactly once, after everything that it reads is complete.
    /// Such a rule can make new terms: it has a `SET`, a `GROUP`, or in its head a
    /// blank node or a triple term with a variable.
    #[must_use]
    pub fn runs_once(&self) -> bool {
        let computes = |part: &RuleElement| {
            matches!(
                part.element,
                Element::Set(_) | Element::Group(_) | Element::Combined(_)
            )
        };
        self.body.iter().any(computes) || self.head.iter().any(Self::makes_term)
    }
    fn makes_term(template: &TriplePattern) -> bool {
        let mut makes = false;
        template.visit_blank_nodes(&mut |_| makes = true);
        for term in [&template.subject, &template.object] {
            if let TermPattern::Triple(triple) = term {
                triple.visit_variables(&mut |_| makes = true);
            }
        }
        makes
    }
    pub(super) fn label(&self, index: usize) -> RuleLabel {
        RuleLabel {
            index: RuleIndex::new(index),
            name: self.name.clone(),
            position: self.position,
            source: self.source.clone(),
        }
    }
}

/// The name of a text with rules, such as that of its file.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct RuleSource(String);
impl RuleSource {
    /// A name to show in messages.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self(name.to_owned())
    }
}
impl fmt::Display for RuleSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Says in a message which rule is meant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RuleLabel {
    /// Its place among the rules of the set, starting at zero.
    pub index: RuleIndex,
    /// Its name, if it has one.
    pub name: Option<Iri<String>>,
    /// Where it starts in the text.
    pub position: Position,
    /// The text, if that has a name. See [`RuleSet::union`](super::RuleSet::union).
    pub source: Option<RuleSource>,
}
impl fmt::Display for RuleLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            Some(name) => write!(f, "the rule <{}> at {}", name.as_str(), self.position),
            None => write!(f, "the rule at {}", self.position),
        }?;
        match &self.source {
            Some(source) => write!(f, " of {source}"),
            None => Ok(()),
        }
    }
}
