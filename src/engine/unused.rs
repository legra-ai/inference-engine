//! The statements of OWL that the selected rules do not use (ADR 0020).
use super::Short;
use crate::reasoning::{RuleBlock, RuleSelection};
use std::{cmp::Reverse, collections::HashSet, fmt};

/// Which terms of OWL the rules of a run read.
pub(crate) struct OwlReading {
    /// In N-Triples syntax.
    // bounded: the constants of the finite catalogue and of the rule files.
    read: HashSet<String>,
}
impl OwlReading {
    const NAMESPACE: &str = "<http://www.w3.org/2002/07/owl#";
    const IMPORTS: &str = "imports";
    const MAXIMA: [&str; 2] = ["maxCardinality", "maxQualifiedCardinality"];
    /// Terms that say nothing a rule could use: declarations, ontology headers,
    /// annotations, and classes of nodes whose other statements have the meaning.
    const WITHOUT_LOGIC: [&str; 26] = [
        "Annotation",
        "AnnotationProperty",
        "Axiom",
        "Class",
        "DataRange",
        "DatatypeProperty",
        "DeprecatedClass",
        "DeprecatedProperty",
        "NamedIndividual",
        "NegativePropertyAssertion",
        "ObjectProperty",
        "Ontology",
        "OntologyProperty",
        "Restriction",
        "Thing",
        "annotatedProperty",
        "annotatedSource",
        "annotatedTarget",
        "backwardCompatibleWith",
        "deprecated",
        "incompatibleWith",
        "priorVersion",
        "topDataProperty",
        "topObjectProperty",
        "versionIRI",
        "versionInfo",
    ];

    /// What the selection reads, and the IRIs that rule files name.
    pub fn new<'a>(selection: &RuleSelection, named: impl Iterator<Item = &'a str>) -> Self {
        let selected = selection.read_terms();
        let read = selected.map(|iri| format!("<{}>", iri.as_str()));
        Self {
            read: read.chain(named.map(|iri| format!("<{iri}>"))).collect(),
        }
    }
    /// The name of a term in the namespace of OWL.
    fn local(term: &str) -> Option<&str> {
        term.strip_prefix(Self::NAMESPACE)?.strip_suffix('>')
    }
    /// What has to be known of a statement to tell whether the rules use this term, which
    /// is its predicate or its class. `None` if they do, or if there is nothing to use.
    pub fn doubt(&self, term: &str) -> Option<Doubt> {
        let local = Self::local(term)?;
        if Self::MAXIMA.contains(&local) {
            let read = self.read.contains(term);
            return Some(if read { Doubt::Value } else { Doubt::None });
        }
        let used = Self::WITHOUT_LOGIC.contains(&local)
            || local != Self::IMPORTS && self.read.contains(term);
        (!used).then_some(Doubt::None)
    }
    /// Whether a term in N-Triples syntax is a number that is 0 or 1. Rules compare a
    /// maximum with no other values.
    pub fn is_zero_or_one(term: &str) -> bool {
        let Some((lexical, datatype)) = term
            .strip_prefix('"')
            .and_then(|literal| literal.split_once("\"^^"))
        else {
            return false;
        };
        let lexical = lexical.strip_prefix('+').unwrap_or(lexical);
        let (whole, fraction) = lexical.split_once('.').unwrap_or((lexical, ""));
        !datatype.ends_with("#string>")
            && !whole.is_empty()
            && matches!(whole.trim_start_matches('0'), "" | "1")
            && fraction.bytes().all(|digit| digit == b'0')
    }
}
/// What decides whether a statement is used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Doubt {
    /// Nothing: no selected rule reads the term.
    None,
    /// The value: rules read the term only with some values.
    Value,
}

/// Why the selected rules do not use some statements with one term.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum UnusedReason {
    /// No rule set reads the term.
    Unknown,
    /// Rule sets that were not selected read it.
    // bounded: the few rule blocks.
    NotSelected(Vec<RuleBlock>),
    /// A maximum other than 0 and 1.
    Value,
    /// Imported documents are not loaded.
    Imports,
}
/// Statements with one term that the selected rules do not use.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct UnusedTerm {
    /// The name with the prefix `owl:`.
    name: String,
    reason: UnusedReason,
    pub statements: u64,
}
impl UnusedTerm {
    /// `term` is in N-Triples syntax. `value` is whether the rules read it, but not with
    /// the value that it has here.
    pub fn new(term: &str, value: bool, statements: u64) -> Self {
        let local = OwlReading::local(term).unwrap_or(term);
        let reason = if value {
            UnusedReason::Value
        } else if local == OwlReading::IMPORTS {
            UnusedReason::Imports
        } else {
            let iri = term.trim_start_matches('<').trim_end_matches('>');
            let reads = |block: &RuleBlock| block.read_terms().any(|read| read.as_str() == iri);
            // bounded: the few rule blocks.
            let blocks: Vec<_> = RuleBlock::ALL.into_iter().filter(reads).collect();
            if blocks.is_empty() {
                UnusedReason::Unknown
            } else {
                UnusedReason::NotSelected(blocks)
            }
        };
        Self {
            name: format!("owl:{}", Short(local)),
            reason,
            statements,
        }
    }
    pub fn into_reason(self) -> UnusedReason {
        self.reason
    }
    fn blocks(blocks: &[RuleBlock]) -> String {
        // bounded: the few rule blocks.
        let names: Vec<_> = blocks.iter().map(|block| block.name()).collect();
        names.join(" or ")
    }
    /// The message of the result in the report.
    pub fn message(&self) -> String {
        let Self { name, reason, .. } = self;
        let (statements, are, have) = match self.statements {
            1 => ("1 statement".to_owned(), "is", "has"),
            many => (format!("{many} statements"), "are", "have"),
        };
        match reason {
            UnusedReason::Unknown => format!(
                "{statements} with {name} {are} not used by the selected rules. No rule set \
                 reads this term."
            ),
            UnusedReason::NotSelected(blocks) => format!(
                "{statements} with {name} {are} not used by the selected rules. The rule set \
                 {} reads this term.",
                Self::blocks(blocks)
            ),
            UnusedReason::Value => format!(
                "{statements} with {name} {have} a value other than 0 and 1, and {are} not \
                 used by the selected rules. No rule set reads other values."
            ),
            UnusedReason::Imports => format!(
                "{statements} with {name} {are} not used, because imported documents are not \
                 loaded. What they state was not read, unless they are inputs too."
            ),
        }
    }
}
/// The line in the summary.
impl fmt::Display for UnusedTerm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} with {}", self.statements, self.name)?;
        match &self.reason {
            UnusedReason::Unknown => Ok(()),
            UnusedReason::NotSelected(blocks) => {
                write!(f, ", which --rules {} reads", Self::blocks(blocks))
            }
            UnusedReason::Value => write!(f, " and a value other than 0 and 1"),
            UnusedReason::Imports => write!(f, "; imported documents are not loaded"),
        }
    }
}

/// All statements of OWL that the selected rules do not use, for the summary.
#[derive(Clone, Debug, Default)]
pub(crate) struct UnusedOwl {
    statements: u64,
    /// Those with the most statements first.
    // bounded: `LISTED` and one.
    first: Vec<UnusedTerm>,
    others: u64,
}
impl UnusedOwl {
    const LISTED: usize = 10;

    pub fn add(&mut self, term: UnusedTerm) {
        fn order(term: &UnusedTerm) -> (Reverse<u64>, &str, &UnusedReason) {
            (Reverse(term.statements), &term.name, &term.reason)
        }
        self.statements += term.statements;
        let place = self
            .first
            .partition_point(|known| order(known) < order(&term));
        self.first.insert(place, term);
        if self.first.len() > Self::LISTED {
            self.first.pop();
            self.others += 1;
        }
    }
}
/// The lines of the summary. Nothing if there are no such statements.
impl fmt::Display for UnusedOwl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.statements {
            0 => return Ok(()),
            1 => writeln!(f, "1 OWL statement is not used by the selected rules")?,
            many => writeln!(
                f,
                "{many} OWL statements are not used by the selected rules"
            )?,
        }
        for term in &self.first {
            writeln!(f, "  {term}")?;
        }
        if self.others > 0 {
            let terms = if self.others == 1 { "term" } else { "terms" };
            writeln!(f, "  and others, with {} more {terms}", self.others)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
