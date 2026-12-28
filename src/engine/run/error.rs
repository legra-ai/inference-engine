//! How a run ends.
use crate::{
    engine::{Limit, ShapesRefusal},
    reasoning::OverturnedPart,
    shacl::ShapeName,
    sparql_rl::RuleLabel,
};
use rdf_structural_model::Term;
use std::{error::Error, fmt, io};

/// How a run ended that did not fail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use = "a run that ended at a limit has not checked everything"]
pub enum RunEnd {
    /// Everything was derived and checked.
    Complete(RunCounts),
    /// A limit was reached. What the sink got is true, but there can be more.
    Limit(Limit, RunCounts),
}
impl RunEnd {
    /// What the run did, whether it is complete or not.
    #[must_use]
    pub const fn counts(&self) -> &RunCounts {
        match self {
            Self::Complete(counts) | Self::Limit(_, counts) => counts,
        }
    }
    /// Whether everything was derived and checked, and nothing is wrong or unchecked.
    /// Statements without effect are no problem.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        match self {
            Self::Complete(counts) => counts.violations == 0 && counts.warnings == 0,
            Self::Limit(..) => false,
        }
    }
    /// What `sh:conforms` says in the report of the run. `None` if a limit was reached.
    ///
    /// It is not the same as [`Self::is_clean`]: a shape can have results for information, which
    /// count for SHACL and are no problem.
    #[must_use]
    pub const fn conforms(&self) -> Option<bool> {
        match self {
            Self::Complete(counts) => Some(counts.disallowed == 0),
            Self::Limit(..) => None,
        }
    }
}

/// What a run did. A finding counts once, also if SHACL counts it more often.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct RunCounts {
    /// Distinct statements that were read.
    pub statements: u64,
    /// Inferred facts that the sink got, without the statements of a report.
    pub facts: u64,
    /// Findings that the data is wrong.
    pub violations: u64,
    /// Findings that something could not be checked.
    pub warnings: u64,
    /// Findings that change nothing, such as statements without effect.
    pub information: u64,
    /// Results that make `sh:conforms` false: see [`Engine::conformance_disallows`].
    ///
    /// [`Engine::conformance_disallows`]: super::Engine::conformance_disallows
    pub disallowed: u64,
}

/// Why a run has no result.
///
/// The sink can have some facts and findings by then. They are true.
#[derive(Debug)]
#[non_exhaustive]
pub enum EngineError<S, K> {
    /// The source of the statements failed.
    Source(S),
    /// The sink failed.
    Sink(K),
    /// The engine cannot take a statement.
    Statement(RefusedStatement),
    /// The engine cannot run a rule with this map of datatypes.
    Rule(Box<RefusedRule>),
    /// The shapes cannot be used. For shapes of the input this is an error only in a run for
    /// findings alone; others tell it with [`FindingKind::UnusedShapes`].
    ///
    /// [`FindingKind::UnusedShapes`]: super::FindingKind::UnusedShapes
    Shapes(ShapesRefusal),
    /// The scratch files or a thread failed.
    Storage(io::Error),
    /// The evaluation failed in a way that no input should cause.
    Evaluation(Box<dyn Error + Send + Sync>),
}
impl<S: fmt::Display, K: fmt::Display> fmt::Display for EngineError<S, K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => write!(f, "the source of the statements failed: {error}"),
            Self::Sink(error) => write!(f, "the sink of the results failed: {error}"),
            Self::Statement(error) => error.fmt(f),
            Self::Rule(error) => error.fmt(f),
            Self::Shapes(error) => write!(f, "the shapes cannot be used: {error}"),
            Self::Storage(error) => write!(f, "the storage of the run failed: {error}"),
            Self::Evaluation(error) => error.fmt(f),
        }
    }
}
impl<S: Error + 'static, K: Error + 'static> Error for EngineError<S, K> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Source(error) => Some(error),
            Self::Sink(error) => Some(error),
            Self::Storage(error) => Some(error),
            Self::Shapes(error) => Some(error),
            Self::Evaluation(error) => error.source(),
            Self::Statement(_) | Self::Rule(_) => None,
        }
    }
}

/// A statement that the engine cannot take.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RefusedStatement {
    /// The label of a blank node is none that N-Triples can write.
    BlankNodeLabel(String),
    /// A blank node has the scope of those that the engine makes. See
    /// [`Engine::own_scope`](super::Engine::own_scope).
    OwnScope(String),
}
impl fmt::Display for RefusedStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankNodeLabel(label) => {
                write!(f, "{label:?} is no label of a blank node in N-Triples")
            }
            Self::OwnScope(scope) => {
                write!(
                    f,
                    "a blank node has the scope of the engine itself, <{scope}>"
                )
            }
        }
    }
}
impl Error for RefusedStatement {}

/// A rule that states a literal without a value.
#[derive(Clone, Debug)]
pub struct RefusedRule {
    /// The rule, or `None` for a fact of a `DATA` block.
    pub rule: Option<RuleLabel>,
    /// The literal in N-Triples syntax.
    pub literal: String,
}
impl fmt::Display for RefusedRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.rule {
            Some(rule) => rule.fmt(f)?,
            None => f.write_str("a DATA block")?,
        }
        write!(
            f,
            " states {}, which is not a valid literal of its datatype, or too long to tell",
            self.literal
        )
    }
}
impl Error for RefusedRule {}

/// A rule with a `NOT` that a later fact made false, or a `GROUP` that it changed. A
/// conclusion of the rule can be wrong, so the graph has none of the rules of the caller.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct OverturnedRule {
    /// The rule, with its place in the text.
    pub rule: Option<RuleLabel>,
    /// The rule, if it is one of a shapes graph.
    pub shape_rule: Option<ShapeName>,
    /// Which part of the rule it is.
    pub part: OverturnedPart,
    /// The facts that match the `NOT`, or that belong to a group that changed. Rules can
    /// derive facts that are no RDF, such as one with a literal as its subject.
    // bounded: the patterns of one `NOT` or `GROUP`.
    pub facts: Vec<[Term; 3]>,
}
impl OverturnedRule {
    /// What happened, for the message of the finding.
    pub(super) fn sentence(&self) -> String {
        let rule = match (&self.rule, &self.shape_rule) {
            (Some(rule), _) => rule.to_string(),
            (None, Some(rule)) => rule.to_string(),
            (None, None) => "a rule".to_owned(),
        };
        self.part
            .sentence(&rule, self.shape_rule.is_some(), self.facts.len())
    }
}
