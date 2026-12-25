//! `=` and `<` of SPARQL.
use super::{Comparison, term_value::TermValue};
use crate::shacl::OrderedValue;
use rdf_structural_model::{Literal, LiteralFacets, Term};
use std::cmp::Ordering;
use xsd_datatypes::{XsdCalendarDatatype, XsdCalendarValue};

impl Comparison {
    pub(super) fn holds(self, a: &Term, b: &Term) -> Option<bool> {
        if self == Self::Equal {
            return Equality::OPERATOR.of(a, b);
        }
        // `NaN` is a value, but no number is less than it.
        if let (Some(a), Some(b)) = (a.number(), b.number()) {
            return Some(a.compare(&b).is_some_and(|order| self.accepts(order)));
        }
        let (Term::Literal(a), Term::Literal(b)) = (a, b) else {
            return None;
        };
        let (a, b) = (
            OrderedValue::of(&a.as_ref())?,
            OrderedValue::of(&b.as_ref())?,
        );
        a.compare(&b).map(|order| self.accepts(order))
    }
}

/// Whether two terms have the same value.
struct Equality {
    /// Whether `NaN` equals itself: as a part of triple terms, and not for `=`.
    nan: bool,
}
impl Equality {
    const OPERATOR: Self = Self { nan: false };
    const SAME_VALUE: Self = Self { nan: true };

    /// `None` if nobody can tell.
    fn of(&self, a: &Term, b: &Term) -> Option<bool> {
        if let (Some(a), Some(b)) = (a.number(), b.number()) {
            let is_nan = |value: f64| value.is_nan();
            let both_nan = is_nan(a.to_double()) && is_nan(b.to_double());
            return Some(a.compare(&b) == Some(Ordering::Equal) || (self.nan && both_nan));
        }
        if a == b {
            return Some(true);
        }
        match (a, b) {
            (Term::Literal(a), Term::Literal(b)) => Self::literals(a, b),
            (Term::Triple(a), Term::Triple(b)) => {
                // Neither an IRI nor a blank node has the value of another term.
                let same = a.subject() == b.subject() && a.predicate() == b.predicate();
                let objects = Self::SAME_VALUE.of(a.object(), b.object())?;
                Some(same && objects)
            }
            _ => Some(false),
        }
    }
    /// Values of different kinds, such as a date and a time, are never equal.
    fn kind(value: &XsdCalendarValue) -> XsdCalendarDatatype {
        match value.datatype() {
            XsdCalendarDatatype::DateTimeStamp => XsdCalendarDatatype::DateTime,
            other => other,
        }
    }
    /// Literals that are not the same term, and not both numbers.
    fn literals(a: &Literal, b: &Literal) -> Option<bool> {
        match (Known::of(a)?, Known::of(b)?) {
            (Known::Value(a), Known::Value(b)) => {
                if std::mem::discriminant(&a) != std::mem::discriminant(&b) {
                    return Some(false);
                }
                match (&a, &b) {
                    // Whole durations have no order, but a value that differs.
                    (OrderedValue::Duration(a), OrderedValue::Duration(b)) => Some(a == b),
                    (OrderedValue::Calendar(x), OrderedValue::Calendar(y))
                        if Self::kind(x) != Self::kind(y) =>
                    {
                        Some(false)
                    }
                    _ => a.compare(&b).map(Ordering::is_eq),
                }
            }
            // A text with a language equals only the same one.
            _ => Some(false),
        }
    }
}
/// A literal whose value the engine knows.
enum Known {
    Value(OrderedValue),
    /// It has a language.
    Tagged,
}
impl Known {
    fn of(literal: &Literal) -> Option<Self> {
        if !matches!(literal.metadata().facets(), LiteralFacets::None) {
            return Some(Self::Tagged);
        }
        OrderedValue::of(&literal.as_ref()).map(Self::Value)
    }
}
