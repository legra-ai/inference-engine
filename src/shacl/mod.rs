//! SHACL shapes: reading them from a graph and checking them.
//!
//! [`ShapesGraph`] holds the statements that describe shapes, and [`Shapes::read`] turns
//! them into [`Shape`]s, or says which shape is wrong and why. Validation is not part of
//! it yet. Experimental: SHACL 1.2 is a working draft, and every type here can change in
//! any release.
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

#[cfg(any(test, feature = "engine"))]
mod borrowed;
mod conditions;
mod count;
mod discovery;
mod error;
mod expression;
mod graph;
mod ordered_value;
mod parameter;
mod path;
pub mod pattern;
mod reader;
mod recursion;
mod rules;
mod shape;
mod shapes;
mod target;
#[cfg(test)]
pub(crate) mod tests;
mod value_test;
mod values;
pub(crate) mod vocabulary;

#[cfg(any(test, feature = "engine"))]
pub(crate) use borrowed::Borrowed;
pub(crate) use conditions::Conditions;
pub use count::Count;
pub use error::{EvaluationFailure, IllFormed, ShapeError, ShapeName, ShapeProblem};
pub use graph::{GraphTooLarge, ShapesGraph};
pub(crate) use ordered_value::OrderedValue;
pub(crate) use rules::{InferenceRules, Purpose};
pub use shape::{Constraint, Shape, ShapeIndex, ShapeTarget};
pub use shapes::Shapes;
pub use value_test::ValueTest;
