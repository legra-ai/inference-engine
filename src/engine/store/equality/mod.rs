//! Keeps one representative for each class of equal terms of a graph.
//!
//! Each step takes the facts that were added since the last one. They make pairs of
//! terms equal ([`candidates`], [`single`], [`keys`], for keys with many groups also [`alike`]
//! and [`couples`]). The pairs form classes ([`components`]), without
//! those that cannot be ([`violations`], [`exclusive`], [`repair`]). Then every fact about another
//! member becomes the same fact about the representative ([`rewrite`]). At the end the
//! output lists the facts of every member ([`expand`]). [`causes`] tells which names are
//! equal because of a property, restriction or key, for a notice ([`combined`]).
//!
//! Literals with one value are equal as well ([`spellings`], [`values`]). An output that shows
//! one of the equal terms keeps the spellings of the input ([`respell`]), and none has a spelling
//! that only a rule has ([`asked`], and for drafts [`drafted`]). A literal that a rule
//! calculates or a shape names is looked up by its value at once ([`standing`]).
//!
//! All of these read and make sorted runs. Only tables of `Forest` and
//! `Table` are in memory, and they have a limit: with more terms the same
//! work takes more passes.
mod alike;
mod asked;
mod candidates;
mod cause;
mod causes;
mod choice;
mod classes;
mod combined;
mod components;
mod couples;
mod drafted;
mod exclusive;
mod expand;
mod facts;
mod forest;
mod groups;
mod keys;
mod names;
mod ranks;
mod refreshed;
mod renames;
mod repair;
mod respell;
mod reviews;
mod rewrite;
mod settle;
mod single;
mod spellings;
mod standing;
mod step;
#[cfg(test)]
mod tests;
mod typings;
mod values;
mod violations;
use super::Env;
pub(super) use asked::{Asked, Written, WrittenTo};
pub(super) use classes::Classes;
pub(super) use combined::CombinedCounts;
pub(super) use drafted::{Drafted, DraftedRow, DraftedRun};
pub(super) use expand::Expansion;
pub(super) use ranks::Ranks;
pub(super) use respell::Spellings as ReportSpellings;
use sort_governor::ColumnRun;
pub(super) use spellings::Spelled;
use spellings::Spellings;
pub(super) use standing::Standing;
pub(crate) use step::Equated;
pub(super) use values::{Identity, Values};

/// Two terms, sorted by the first.
pub(super) type Pairs = ColumnRun<[u64; 2], 2, Env>;
/// Two terms and the fact that makes them equal: its predicate, object and subject.
type EdgeRow = [u64; 5];
type Edges = ColumnRun<EdgeRow, 5, Env>;
