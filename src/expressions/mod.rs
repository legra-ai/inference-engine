//! Calculates the expressions of rules: `FILTER` and `SET`.
//!
//! An expression can have no value, because of what SPARQL calls an error: a comparison of
//! values without an order, a cast of a text that is no number. That is `None` here. The
//! solution is then dropped, unless `||`, `&&`, `IN` or `IF` do without the value.
mod blank_node;
mod cast;
mod compare;
mod evaluate;
mod expression;
mod function;
mod moment;
mod number;
mod pattern_cache;
mod term_value;
#[cfg(test)]
mod tests;
mod text;
mod translate;

pub(crate) use blank_node::BLANK_NODE_SCOPE;
pub(crate) use evaluate::Evaluator;
pub(crate) use expression::{Comparison, Expression};
pub(crate) use function::Function;
pub(crate) use translate::{Translator, UnsupportedExpression};
