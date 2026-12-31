//! SHACL shapes: reading them from a graph and checking them.
//!
//! [`ShapesGraph`] holds the statements that describe shapes, and [`Shapes::read`] turns
//! them into [`Shape`]s, or says which shape is wrong and why. The complete engine, behind
//! the feature `engine`, checks data against them. Experimental: SHACL 1.2 is a working
//! draft, and every type here can change in any release.
//!
//! The shapes are read as a whole. A construct that is not supported yet is an error, as
//! a validation without it could be taken for a complete one. Deactivated shapes are
//! left out.
//!
//! ```
//! use inference_engine::shacl::{Shapes, ShapesGraph};
//! use rdf_structural_model::{Literal, Term};
//!
//! let sh = |name: &str| format!("http://www.w3.org/ns/shacl#{name}").parse().unwrap();
//! let person = || Term::iri("http://example.org/PersonShape".parse().unwrap());
//! let mut graph = ShapesGraph::default();
//! let class = Term::iri("http://example.org/Person".parse().unwrap());
//! graph.insert(person(), sh("targetClass"), class)?;
//! graph.insert(person(), sh("pattern"), Term::literal(Literal::string("^[a-z]+$")))?;
//!
//! let shapes = Shapes::read(&graph)?;
//! assert_eq!(shapes.len(), 1);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod annotation;
#[cfg(any(test, feature = "engine"))]
mod borrowed;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod by_types;
#[cfg(feature = "engine")]
mod conditions;
mod count;
// The rest of these modules is for rules, which only the engine runs.
#[cfg(feature = "engine")]
mod declared_parameter;
#[cfg(feature = "engine")]
mod disallowed;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod discovery;
mod entailment;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod error;
mod evaluation_failure;
#[cfg(feature = "engine")]
mod expression;
#[cfg(feature = "engine")]
mod functions;
mod graph;
#[cfg(test)]
mod graph_tests;
mod ill_formed;
mod nested;
#[cfg(feature = "engine")]
mod operation;
mod ordered_value;
mod other_terms;
mod parameter;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod path;
pub mod pattern;
#[cfg(feature = "engine")]
mod prefixes;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod reader;
mod recursion;
mod relation;
mod role;
#[cfg(feature = "engine")]
mod rules;
mod shape;
mod shapes;
#[cfg(feature = "engine")]
mod sparql;
mod target;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(feature = "engine")]
mod undescribed;
mod unsupported_case;
mod value_test;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod values;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
pub(crate) mod vocabulary;
#[cfg(feature = "engine")]
mod without_effect;
#[cfg(feature = "engine")]
mod written_path;

#[cfg(feature = "engine")]
pub use crate::sparql_syntax::query::QueryError;
#[cfg(any(test, feature = "engine"))]
pub(crate) use borrowed::Borrowed;
#[cfg(feature = "engine")]
pub(crate) use by_types::ByTypes;
#[cfg(feature = "engine")]
pub(crate) use conditions::Conditions;
pub use count::Count;
#[cfg(feature = "engine")]
pub(crate) use disallowed::Verdict;
#[cfg(feature = "engine")]
pub use disallowed::{DisallowedSeverities, UnknownSeverity};
pub use entailment::Entailment;
pub use error::{ShapeError, ShapeName, ShapeProblem};
pub use evaluation_failure::EvaluationFailure;
pub use graph::{GraphTooLarge, ShapesGraph};
pub use ill_formed::IllFormed;
pub(crate) use ordered_value::OrderedValue;
#[cfg(feature = "engine")]
pub(crate) use rules::{
    CalculatedList, CalculatedNodes, Endless, FailureQuery, InferenceRules, KnownCheck, PartName,
    Purpose, RuleQuery, Switched, Unmade,
};
pub use shape::{Constraint, Nested, Shape, ShapeIndex, ShapeTarget};
pub use shapes::Shapes;
#[cfg(feature = "engine")]
pub(crate) use sparql::{Ignored, QueryBody, QueryConstraint, QueryKind};
#[cfg(feature = "engine")]
pub(crate) use undescribed::Undescribed;
pub use unsupported_case::UnsupportedCase;
pub use value_test::ValueTest;
#[cfg(feature = "engine")]
pub(crate) use written_path::{PathNode, PathStatements, ReadablePath};
