use crate::sparql_rl::RuleLabel;
use crate::sparql_syntax::{BuiltInFunction, Position};
use datalog_structural_model::ProgramValidationError;
use iri_rfc3987::Iri;
use serde::Serialize;
use std::{error::Error, fmt};

/// Something in a checked rule set that has no translation to Datalog yet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LoweringError {
    /// Where the element or data block starts that has it.
    pub position: Position,
    /// The rule, unless it is in a data block.
    pub rule: Option<Box<RuleLabel>>,
    /// What it is.
    pub reason: LoweringErrorReason,
}
impl fmt::Display for LoweringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.position)?;
        if let Some(rule) = &self.rule {
            write!(f, "in {rule}, ")?;
        }
        self.reason.fmt(f)
    }
}
impl Error for LoweringError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.reason {
            LoweringErrorReason::Rejected(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// What has no translation to Datalog yet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum LoweringErrorReason {
    /// A function that the Datalog model does not have, or not with the meaning that it
    /// has here: `NOW`, `BNODE` with an argument, and those for base directions.
    Function(BuiltInFunction),
    /// A function named by an IRI that is no cast of SPARQL.
    CustomFunction(Iri<String>),
    /// A cast with a number of arguments other than one.
    CastArguments {
        /// The datatype.
        datatype: Iri<String>,
        /// How many arguments there are.
        found: usize,
    },
    /// Triple terms nested deeper than Datalog programs can be.
    NestedTripleTerm {
        /// The most levels.
        limit: usize,
    },
    /// A property path that stands for more sequences of properties than the limit, or for
    /// longer ones.
    PathTooLong {
        /// The most that is allowed.
        limit: usize,
    },
    /// A data block with a variable. The parser accepts none.
    VariableInData,
    /// The rule depends on itself in a way that is allowed here, but its translation
    /// has no order. See the page about rules for when this happens.
    NoOrder,
    /// Checking the Datalog program takes more comparisons than the limit.
    TooManyComparisons {
        /// The most that is allowed.
        limit: usize,
    },
    /// The Datalog model does not accept the program.
    Rejected(Box<ProgramValidationError>),
}
impl fmt::Display for LoweringErrorReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Function(BuiltInFunction::BNode) => {
                f.write_str("BNODE with an argument is not supported yet; BNODE() is")
            }
            Self::Function(function) => write!(f, "{function} is not supported yet"),
            Self::CustomFunction(name) => {
                write!(f, "the function <{}> is not supported", name.as_str())
            }
            Self::CastArguments { datatype, found } => write!(
                f,
                "the cast <{}> takes one argument, but has {found}",
                datatype.as_str()
            ),
            Self::NestedTripleTerm { limit } => write!(
                f,
                "triple terms nested deeper than {limit} levels are not supported yet"
            ),
            Self::PathTooLong { limit } => write!(
                f,
                "this property path stands for more than {limit} sequences of properties, or for \
                 one with more steps than that"
            ),
            Self::VariableInData => f.write_str("data cannot contain a variable"),
            Self::NoOrder => f.write_str(
                "a rule that depends on itself is not supported yet if a NOT in it reads a \
                 variable from outside only in a FILTER or a path, or if a NOT could match a new blank \
                 node of its head",
            ),
            Self::TooManyComparisons { limit } => write!(
                f,
                "checking the translated rules needs more than {limit} comparisons"
            ),
            Self::Rejected(error) => write!(f, "the translated rule is not accepted: {error}"),
        }
    }
}
