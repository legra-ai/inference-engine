//! Keeps one representative for each class of equal terms of a graph.
//!
//! Each step takes the facts that were added since the last one. They make pairs of
//! terms equal ([`candidates`]). The pairs form classes ([`components`]), without
//! those that cannot be ([`violations`], [`repair`]). Then every fact about another
//! member becomes the same fact about the representative ([`rewrite`]). At the end the
//! output lists the facts of every member ([`expand`]). [`causes`] tells which names are
//! equal because of a property, for a notice ([`combined`]).
//!
//! All of these read and make sorted runs. Only tables of `Forest` and
//! `Table` are in memory, and they have a limit: with more terms the same
//! work takes more passes.
mod candidates;
mod causes;
mod classes;
mod combined;
mod components;
mod expand;
mod forest;
mod groups;
mod names;
mod ranks;
mod renames;
mod repair;
mod reviews;
mod rewrite;
mod step;
#[cfg(test)]
mod tests;
mod values;
mod violations;
use super::Env;
pub(super) use classes::Classes;
pub(super) use combined::CombinedSession;
pub(super) use expand::Expansion;
pub(super) use ranks::Ranks;
use sort_governor::ColumnRun;
pub(in crate::cli) use step::Equated;

/// Two terms, sorted by the first.
type Pairs = ColumnRun<[u64; 2], 2, Env>;
/// Two terms and the fact that makes them equal: its predicate, object and subject.
type EdgeRow = [u64; 5];
type Edges = ColumnRun<EdgeRow, 5, Env>;
