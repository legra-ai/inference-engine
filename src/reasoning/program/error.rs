use datalog_structural_model::{
    DatalogFeature, PredicateSymbol, ProgramValidationError, RuleIndex,
};
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};

/// Why a Datalog program cannot be executed. No part of it was changed or left out.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
            Self::UnknownRelation {
                rule,
                relation,
                arity,
            } => write!(
                f,
                "{rule} uses the relation {} with {arity} positions, which the engine does not have",
                relation.as_str()
            ),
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
