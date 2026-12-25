//! What a `GROUP` calculates from the solutions of one group.
use super::{
    number::Sum,
    term_value::{Make, TermValue},
};
use crate::shacl::OrderedValue;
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
    Best(Option<(Ranked, N)>, Ordering),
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
                Self::improve(best, *better, (Ranked::of(term), name));
            }
            Self::Sum(sum) => {
                let number = term.number();
                *sum = sum
                    .take()
                    .and_then(|sum| number.and_then(|number| sum.plus(&number)));
            }
        }
    }
    fn improve(best: &mut Option<(Ranked, N)>, better: Ordering, other: (Ranked, N)) {
        let is_better = |known: &(Ranked, N)| other.0.compare(&known.0) == better;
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

/// A term with its place among all terms, as `ORDER BY` of SPARQL has them: blank nodes, IRIs,
/// literals and triple terms. SPARQL leaves the order of many literals open. Here values
/// that can be compared come together by kind, and all other literals after them.
#[derive(Debug)]
pub(crate) struct Ranked {
    kind: u8,
    value: Option<OrderedValue>,
    /// Tells terms apart that have no order otherwise, so that the result is always the same.
    text: String,
}
impl Ranked {
    fn of(term: &Term) -> Self {
        let mut value = None;
        let kind = match term {
            Term::BlankNode(_) => 0,
            Term::Iri(_) => 1,
            Term::Literal(literal) => {
                value = OrderedValue::of(&literal.as_ref());
                match &value {
                    Some(OrderedValue::Number(_)) => 2,
                    Some(OrderedValue::Text(_)) => 3,
                    Some(OrderedValue::Boolean(_)) => 4,
                    Some(OrderedValue::Calendar(_)) => 5,
                    Some(OrderedValue::Duration(_)) => 6,
                    None => 7,
                }
            }
            Term::Triple(_) => 8,
            Term::Extension(never) => match *never {},
        };
        let text = match term {
            Term::BlankNode(node) => node.label().to_owned(),
            Term::Iri(iri) => iri.as_str().to_owned(),
            Term::Literal(literal) => {
                let metadata = literal.metadata();
                format!("{} {:?}", literal.lexical(), metadata)
            }
            term => format!("{term:?}"),
        };
        Self { kind, value, text }
    }
    fn compare(&self, other: &Self) -> Ordering {
        let kinds = self.kind.cmp(&other.kind);
        let values = || match (&self.value, &other.value) {
            (Some(a), Some(b)) => a.compare(b).unwrap_or(Ordering::Equal),
            _ => Ordering::Equal,
        };
        let texts = || self.text.cmp(&other.text);
        kinds.then_with(values).then_with(texts)
    }
}
