use datalog_structural_model::{
    ConstantSymbol, DatalogFeature, PredicateSymbol, ProgramValidationError, RuleIndex,
};
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};

/// Why a Datalog program cannot be executed. No part of it was changed or left out.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub enum ProgramError {
    /// The program is not valid Datalog.
    Invalid(ProgramValidationError),
    /// A rule uses a language feature that the engine does not have.
    Unsupported {
        /// The first rule that needs it.
        rule: RuleIndex,
        /// The feature, as the shared model names it.
        feature: DatalogFeature,
    },
    /// A rule has something that the shared model got after this version of the engine.
    Unknown {
        /// The first rule that has it.
        rule: RuleIndex,
        /// What it is a new kind of.
        part: RulePart,
    },
    /// A rule reads or concludes a relation that the engine cannot supply or store,
    /// or one with another number of positions.
    UnknownRelation {
        /// The first rule that uses it.
        rule: RuleIndex,
        /// Name of the relation.
        relation: PredicateSymbol,
        /// How many positions the rule gives it.
        arity: usize,
    },
    /// A constant of a rule starts as a literal, but is none in N-Triples.
    InvalidConstant {
        /// The first rule that has it.
        rule: RuleIndex,
        /// The constant.
        constant: ConstantSymbol,
    },
    /// A regular expression that a rule has as it is cannot be used.
    InvalidPattern {
        /// The first rule that has one.
        rule: RuleIndex,
        /// What is wrong with it.
        reason: String,
    },
    /// Data that belongs to a program has something that is no triple of terms.
    InvalidFact {
        /// Its position among the facts.
        fact: usize,
    },
}
/// A part of a rule that comes in several kinds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RulePart {
    /// One of the literals of a body.
    Literal,
    /// A term.
    Term,
}
impl fmt::Display for RulePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Literal => "body literal",
            Self::Term => "term",
        })
    }
}
impl ProgramError {
    /// The rule that it is about, if it is about one.
    #[must_use]
    pub const fn rule(&self) -> Option<RuleIndex> {
        match self {
            Self::Unsupported { rule, .. }
            | Self::Unknown { rule, .. }
            | Self::UnknownRelation { rule, .. }
            | Self::InvalidConstant { rule, .. }
            | Self::InvalidPattern { rule, .. } => Some(*rule),
            Self::Invalid(_) | Self::InvalidFact { .. } => None,
        }
    }
}
impl fmt::Display for ProgramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => error.fmt(f),
            Self::Unsupported { rule, feature } => {
                write!(
                    f,
                    "{rule} needs an unsupported Datalog feature: {feature:?}"
                )
            }
            Self::Unknown { rule, part } => {
                write!(
                    f,
                    "{rule} has a kind of {part} that this version of the engine does not know"
                )
            }
            Self::UnknownRelation {
                rule,
                relation,
                arity,
            } => write!(
                f,
                "{rule} uses the relation {} with {arity} positions, which the engine does not have",
                relation.as_str()
            ),
            Self::InvalidConstant { rule, constant } => {
                write!(
                    f,
                    "{rule} has a constant that is no term: {}",
                    constant.as_str()
                )
            }
            Self::InvalidPattern { rule, reason } => write!(f, "{rule}: {reason}"),
            Self::InvalidFact { fact } => {
                write!(f, "the fact at position {fact} is no triple of terms")
            }
        }
    }
}
impl Error for ProgramError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Invalid(error) => Some(error),
            _ => None,
        }
    }
}
