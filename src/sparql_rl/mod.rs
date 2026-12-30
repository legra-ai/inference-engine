//! SPARQL 1.2 RL, the rule language of the W3C Data Shapes working group.
//!
//! Reads the text of a rule set, checks it, orders its rules into layers and
//! translates it to Datalog. [`CheckedRuleSet::executable`] gives the program to run.
//! [`Reasoner`](crate::reasoning::Reasoner) and [`Rdfs12Closure`](crate::entailment::Rdfs12Closure) run
//! programs with patterns and `NOT` over a store of the caller. Only the engine of the command
//! has values, groups, new terms and the input for `GROUND`. Experimental: it follows a
//! working draft, and every type here can change in any release. The types for SPARQL
//! syntax will move to a crate of their own.
//!
//! ```
//! use inference_engine::sparql_rl::{ParseOptions, RuleLimits, RuleSet};
//!
//! let text = "PREFIX : <http://example.org/>
//!     RULE { ?x :safe true } WHERE { ?x a :Component NOT { ?x :status :broken } }
//!     RULE { ?x :status :broken } WHERE { ?x :uses ?y . ?y :status :broken }";
//! let limits = RuleLimits::standard();
//! let rules = RuleSet::parse(text, &ParseOptions::default(), &limits)?;
//! let checked = rules.check(&limits)?;
//! assert_eq!(checked.layers().len(), 2);
//! assert_eq!(checked.lower(&limits)?.layers().len(), 2);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod checked;
mod components;
mod construct;
mod dependency;
// Queries of SHACL rules use the rest of it, and only the engine runs those.
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod element;
mod error;
mod executable;
mod limits;
mod lowering;
mod parser;
mod rule;
mod rule_set;
mod stratification;
mod union;
mod well_formed;

pub use checked::CheckedRuleSet;
pub use construct::{ConstructError, UnsupportedSparql};
pub use dependency::{Dependency, DependencyGraph, DependencyKind};
pub use error::{CheckError, ParseError, UnstratifiableRules};
pub use executable::{ExecutableRuleSet, ExecutionError};
pub use limits::RuleLimits;
pub use lowering::{
    BASE_TRIPLE_RELATION, LoweredLayer, LoweredRuleSet, LoweredRules, LoweringError,
    LoweringErrorReason,
};
pub use rule::{RuleLabel, RuleSource};
pub use rule_set::{Import, RuleSet};
pub use stratification::Layer;
pub use well_formed::{WellFormednessError, WellFormednessProblem};

/// What the types above contain of the syntax shared with SPARQL. Experimental.
pub use crate::sparql_syntax::{
    BlankNode, BlankNodeLabel, BuiltInFunction, ParseOptions, Position, SyntaxError,
    SyntaxErrorReason, SyntaxLimits, Variable,
};

#[cfg(feature = "engine")]
pub(crate) use crate::sparql_syntax::{AggregateArgument, AggregateCall, AggregateFunction};
#[cfg(feature = "engine")]
pub(crate) use crate::sparql_syntax::{BinaryOperator, BuiltInCall, Expression, UnaryOperator};
#[cfg(feature = "engine")]
pub(crate) use crate::sparql_syntax::{
    Path, PathPattern, PredicatePattern, Repetition, TermPattern, TriplePattern, TriplesItem,
};
#[cfg(feature = "engine")]
pub(crate) use construct::{BoundValue, ConstructQuery, Origin, RuleFocus};
#[cfg(feature = "engine")]
pub(crate) use dependency::Growth;
#[cfg(feature = "engine")]
pub(crate) use element::Source;
pub(crate) use element::{
    AggregateAssignment, Assignment, Combined, Conforming, Constructed, Element, Group,
    MatchedGraph, Negation, PathStart, RepeatedPath, RuleElement, Target,
};
pub(crate) use rule::Rule;

use rule_set::DataBlock;
