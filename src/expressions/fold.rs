//! What an aggregate of a query calculates.
use super::{
    aggregate::Aggregated,
    number::{Number, Operation, Sum},
    term_order::TermOrder,
    term_value::{Make, TermValue},
};
use crate::sparql_syntax::query::AggregateKind;
use rdf_structural_model::Term;

/// The value of an aggregate of a query while the solutions of a group arrive. `N` names a
/// term.
///
/// An argument can have no value, which SPARQL calls an error. `COUNT` leaves it out. `SUM`,
/// `AVG` and `GROUP_CONCAT` have no value then. So has `MIN`, as "no value" is the lowest one
/// in the order of SPARQL (15.1), and `MAX` has one if any argument has. `SAMPLE` can take
/// what it wants, which here is the smallest value.
#[derive(Debug)]
pub(crate) enum Fold<N> {
    Count(u64),
    /// `None` after something that is no number.
    Sum(Option<Sum>),
    Average(Option<Sum>, u64),
    /// Whether there was an error, and the best term so far.
    Min(bool, Option<(TermOrder, N)>),
    Max(Option<(TermOrder, N)>),
    Sample(Option<(TermOrder, N)>),
    Text(Joined),
}
/// The strings so far.
#[derive(Debug)]
pub(crate) struct Joined {
    /// `None` after something that is no string.
    // bounded: one term, which has to fit into memory as every term.
    text: Option<String>,
    separator: String,
    is_empty: bool,
}
impl<N> Fold<N> {
    pub fn new(kind: &AggregateKind) -> Self {
        match kind {
            AggregateKind::Count => Self::Count(0),
            AggregateKind::Sum => Self::Sum(Some(Sum::default())),
            AggregateKind::Avg => Self::Average(Some(Sum::default()), 0),
            AggregateKind::Min => Self::Min(false, None),
            AggregateKind::Max => Self::Max(None),
            AggregateKind::Sample => Self::Sample(None),
            AggregateKind::GroupConcat { separator } => Self::Text(Joined {
                text: Some(String::new()),
                separator: separator.clone(),
                is_empty: true,
            }),
        }
    }
    /// Take in the argument for one solution, `None` for an error.
    pub fn add(&mut self, value: Option<(&Term, N)>) {
        match self {
            Self::Count(count) => *count += u64::from(value.is_some()),
            Self::Sum(sum) => Self::plus(sum, value),
            Self::Average(sum, count) => {
                Self::plus(sum, value);
                *count += 1;
            }
            Self::Min(has_error, best) => match value {
                Some(value) => Self::improve(best, value, |new, known| new < known),
                None => *has_error = true,
            },
            Self::Max(best) => {
                if let Some(value) = value {
                    Self::improve(best, value, |new, known| new > known);
                }
            }
            Self::Sample(best) => {
                if let Some(value) = value {
                    Self::improve(best, value, |new, known| new < known);
                }
            }
            Self::Text(joined) => joined.add(value.map(|(term, _)| term)),
        }
    }
    /// Count a solution whose argument nobody has to read.
    pub const fn count(&mut self) {
        if let Self::Count(count) = self {
            *count += 1;
        }
    }
    fn plus(sum: &mut Option<Sum>, value: Option<(&Term, N)>) {
        let number = value.and_then(|(term, _)| term.number());
        *sum = sum
            .take()
            .and_then(|sum| number.and_then(|number| sum.plus(&number)));
    }
    fn improve(
        best: &mut Option<(TermOrder, N)>,
        (term, name): (&Term, N),
        is_better: impl Fn(&TermOrder, &TermOrder) -> bool,
    ) {
        let order = TermOrder::of(term);
        if best
            .as_ref()
            .is_none_or(|(known, _)| is_better(&order, known))
        {
            *best = Some((order, name));
        }
    }
    /// The number of solutions so far, if this is `COUNT`.
    pub const fn counted(&self) -> Option<u64> {
        match self {
            Self::Count(count) => Some(*count),
            _ => None,
        }
    }
    /// `None` for an error.
    pub fn finish(self) -> Option<Aggregated<N>> {
        let new = |term: Option<Term>| term.map(Aggregated::New);
        match self {
            Self::Count(count) => new(Make::number(&count.into())),
            Self::Sum(sum) => new(Make::number(&sum?.total())),
            Self::Average(sum, 0) => new(Make::number(&sum?.total())),
            Self::Average(sum, count) => {
                let average = Operation::Divide.of(&sum?.total(), &Number::from(count))?;
                new(Make::number(&average))
            }
            Self::Min(true, _) => None,
            Self::Min(false, best) | Self::Max(best) | Self::Sample(best) => {
                best.map(|(_, name)| Aggregated::Known(name))
            }
            Self::Text(joined) => new(joined.text.map(Make::text)),
        }
    }
}
impl Joined {
    fn add(&mut self, term: Option<&Term>) {
        let added = term.and_then(TermValue::text);
        match (&mut self.text, added) {
            (Some(text), Some(added)) => {
                if !self.is_empty {
                    text.push_str(&self.separator);
                }
                text.push_str(added.lexical);
                self.is_empty = false;
            }
            _ => self.text = None,
        }
    }
}
