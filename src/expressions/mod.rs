//! Calculates the expressions of rules: `FILTER`, `SET` and what a `GROUP` collects.
//!
//! An expression can have no value, because of what SPARQL calls an error: a comparison of
//! values without an order, a cast of a text that is no number. That is `None` here. The
//! solution is then dropped, unless `||`, `&&`, `IN` or `IF` do without the value.
mod aggregate;
mod cast;
mod compare;
mod digest;
mod evaluate;
mod expression;
#[cfg(feature = "engine")]
mod fold;
mod function;
mod moment;
mod new_term;
mod number;
mod pattern_cache;
mod term_order;
#[cfg(all(test, feature = "engine"))]
mod term_order_tests;
mod term_value;
#[cfg(test)]
mod tests;
mod text;
mod translate;

pub(crate) use aggregate::Aggregate;
#[cfg(feature = "engine")]
pub(crate) use aggregate::{Accumulator, Aggregated};
pub(crate) use evaluate::Evaluator;
pub(crate) use expression::{Comparison, Expression};
#[cfg(feature = "engine")]
pub(crate) use fold::Fold;
pub(crate) use function::{Function, NewTerm};
pub(crate) use new_term::{BLANK_NODE_SCOPE, Places, Scope};
#[cfg(feature = "engine")]
pub(crate) use term_order::TermOrder;
pub(crate) use translate::{Translator, UnsupportedExpression};
