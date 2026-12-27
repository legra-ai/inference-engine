//! What a `GROUP` calculates from the solutions of one group.
use super::{
    number::Sum,
    term_order::TermOrder,
    term_value::{Make, TermValue},
};
use rdf_structural_model::Term;
use std::cmp::Ordering;

/// A function over all solutions of a group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Aggregate {
    /// How many solutions there are.
    Count,
    /// How many different terms a variable has.
    CountDistinct,
    Min,
    Max,
    Sum,
}
impl Aggregate {
    /// The datatypes that a new value can have. The others are terms of the solutions.
    pub const fn datatypes(self) -> &'static [&'static str] {
        match self {
            Self::Count | Self::CountDistinct => &["integer"],
            Self::Sum => &["integer", "decimal", "float", "double"],
            Self::Min | Self::Max => &[],
        }
    }
}

/// The value of an aggregate while the solutions of a group arrive. `N` names a term.
#[derive(Debug)]
pub(crate) enum Accumulator<N> {
    Count(u64),
    /// The best term so far, and which of two terms is better.
    Best(Option<(TermOrder, N)>, Ordering),
    /// `None` after something that is no number.
    Sum(Option<Sum>),
}
/// What an aggregate has in the end.
pub(crate) enum Aggregated<N> {
    /// A term of a solution.
    Known(N),
    New(Term),
}
impl<N> Accumulator<N> {
    pub fn new(aggregate: Aggregate) -> Self {
        match aggregate {
            Aggregate::Count | Aggregate::CountDistinct => Self::Count(0),
            Aggregate::Min => Self::Best(None, Ordering::Less),
            Aggregate::Max => Self::Best(None, Ordering::Greater),
            Aggregate::Sum => Self::Sum(Some(Sum::default())),
        }
    }
    pub const fn count(&mut self) {
        if let Self::Count(count) = self {
            *count += 1;
        }
    }
    /// Take in the value of the variable in one solution.
    pub fn add(&mut self, term: &Term, name: N) {
        match self {
            Self::Count(count) => *count += 1,
            Self::Best(best, better) => {
                Self::improve(best, *better, (TermOrder::of(term), name));
            }
            Self::Sum(sum) => {
                let number = term.number();
                *sum = sum
                    .take()
                    .and_then(|sum| number.and_then(|number| sum.plus(&number)));
            }
        }
    }
    fn improve(best: &mut Option<(TermOrder, N)>, better: Ordering, other: (TermOrder, N)) {
        let is_better = |known: &(TermOrder, N)| other.0.cmp(&known.0) == better;
        if best.as_ref().is_none_or(is_better) {
            *best = Some(other);
        }
    }
    /// Take in what the same aggregate has for other solutions of the group.
    pub fn merge(&mut self, other: Self) {
        match (self, other) {
            (Self::Count(count), Self::Count(other)) => *count += other,
            (Self::Best(best, better), Self::Best(Some(other), _)) => {
                Self::improve(best, *better, other);
            }
            (Self::Sum(sum), Self::Sum(other)) => {
                let both = sum.take().zip(other);
                *sum = both.and_then(|(one, other)| one.with(other));
            }
            _ => {}
        }
    }
    /// `None` for an error: a sum of something that is no number, or the least term of none.
    pub fn finish(self) -> Option<Aggregated<N>> {
        match self {
            Self::Count(count) => Make::number(&count.into()).map(Aggregated::New),
            Self::Best(best, _) => best.map(|(_, name)| Aggregated::Known(name)),
            Self::Sum(sum) => Make::number(&sum?.total()).map(Aggregated::New),
        }
    }
}
