//! Counters that a condition stops.
use super::growth::Scope;
use crate::sparql_rl::Assignment;
use crate::sparql_syntax::{BinaryOperator, Expression, Variable};
use rdf_structural_model::Literal;

impl Scope<'_> {
    /// The variable that a counter reads, if a filter here stops the counter, as with
    /// `?n + 1` and `?n < 10`.
    ///
    /// The step is an integer that is written out, and so is the limit in the direction of the
    /// step. Each result is then between what was counted and the limit, or one step after it. So
    /// a counter makes nothing without end, also of what other rules make of its results.
    pub fn stopped<'s>(&self, set: &'s Assignment) -> Option<&'s Variable> {
        let Expression::Binary {
            operator,
            left,
            right,
        } = &set.expression
        else {
            return None;
        };
        let (counted, step) = match (operator, &**left, &**right) {
            (BinaryOperator::Add, Expression::Variable(counted), Expression::Literal(step))
            | (BinaryOperator::Add, Expression::Literal(step), Expression::Variable(counted)) => {
                (counted, step.integer()?)
            }
            (
                BinaryOperator::Subtract,
                Expression::Variable(counted),
                Expression::Literal(step),
            ) => (counted, step.integer()?.checked_neg()?),
            _ => return None,
        };
        let names = [counted, &set.variable];
        let mut filters = self.filters.iter();
        let is_stopped = step != 0 && filters.any(|filter| filter.limits(names, step > 0));
        is_stopped.then_some(counted)
    }
}
impl Expression {
    /// Whether it is only true if one of these variables is at most, or at least, some integer.
    fn limits(&self, names: [&Variable; 2], at_most: bool) -> bool {
        use BinaryOperator as Is;
        let (operator, left, right) = match self {
            Self::And(parts) => return parts.iter().any(|part| part.limits(names, at_most)),
            Self::Binary {
                operator,
                left,
                right,
            } => (operator, &**left, &**right),
            _ => return false,
        };
        let is_less = match operator {
            Is::Less | Is::LessOrEqual => true,
            Is::Greater | Is::GreaterOrEqual => false,
            _ => return false,
        };
        let (name, limit, limits_above) = match (left, right) {
            (Self::Variable(name), Self::Literal(limit)) => (name, limit, is_less),
            (Self::Literal(limit), Self::Variable(name)) => (name, limit, !is_less),
            _ => return false,
        };
        names.contains(&name) && limits_above == at_most && limit.integer().is_some()
    }
}
trait WrittenInteger {
    /// Its value, if it is an `xsd:integer` of a usual size.
    fn integer(&self) -> Option<i64>;
}
impl WrittenInteger for Literal {
    fn integer(&self) -> Option<i64> {
        let datatype = self.metadata().datatype().as_str();
        let is_integer = datatype == "http://www.w3.org/2001/XMLSchema#integer";
        is_integer.then(|| self.lexical().parse().ok()).flatten()
    }
}
