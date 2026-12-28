use super::LoweringErrorReason;
use super::expressions::Lowered;
use super::symbols::Atoms;
use crate::sparql_syntax::{
    BinaryOperator, BuiltInCall, BuiltInFunction as Function, Expression, UnaryOperator,
};
use datalog_structural_model::{BindExpr, BuiltinFilter, Term};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;

type Condition = BuiltinFilter<BindExpr>;

/// The two values of `xsd:boolean`.
pub(super) struct Truth;
impl Truth {
    pub fn constant(value: bool) -> Lowered<Term> {
        let datatype = Iri::<String>::known("http://www.w3.org/2001/XMLSchema#boolean");
        match Literal::typed(value.to_string(), datatype) {
            Ok(literal) => Ok(Atoms::literal(&literal)),
            // Only the datatypes of strings with a language are refused.
            Err(_) => Err(LoweringErrorReason::Function(Function::If)),
        }
    }
}

impl BuiltInCall {
    /// Whether the Datalog model has this function as a condition and not as a value.
    pub(super) const fn is_condition(&self) -> bool {
        matches!(
            self.function,
            Function::LangMatches
                | Function::Contains
                | Function::StrStarts
                | Function::StrEnds
                | Function::SameTerm
                | Function::IsIri
                | Function::IsUri
                | Function::IsBlank
                | Function::IsLiteral
                | Function::IsNumeric
                | Function::Regex
                | Function::IsTriple
                | Function::HasLang
                | Function::HasLangDir
        )
    }
    fn condition(&self) -> Lowered<Condition> {
        let mut arguments = self.arguments.iter().map(Expression::value);
        // The parser checks how many arguments each function has.
        let mut next = || match arguments.next() {
            Some(argument) => argument,
            None => Err(LoweringErrorReason::Function(self.function)),
        };
        Ok(match self.function {
            Function::LangMatches => Condition::LangMatches(next()?, next()?),
            Function::Contains => Condition::Contains(next()?, next()?),
            Function::StrStarts => Condition::StrStarts(next()?, next()?),
            Function::StrEnds => Condition::StrEnds(next()?, next()?),
            Function::SameTerm => Condition::SameTerm(next()?, next()?),
            Function::IsIri | Function::IsUri => Condition::IsIri(next()?),
            Function::IsBlank => Condition::IsBlank(next()?),
            Function::IsLiteral => Condition::IsLiteral(next()?),
            Function::IsNumeric => Condition::IsNumeric(next()?),
            Function::IsTriple => Condition::IsTriple(next()?),
            Function::HasLang => Condition::HasLang(next()?),
            Function::HasLangDir => Condition::HasLangDir(next()?),
            Function::Regex => Condition::RegexMatch {
                value: next()?,
                pattern: next()?,
                flags: self.arguments.get(2).map(|_| next()).transpose()?,
            },
            function => return Err(LoweringErrorReason::Function(function)),
        })
    }
}

impl Expression {
    /// The condition that this has a true effective boolean value.
    pub(super) fn condition(&self) -> Lowered<Condition> {
        Ok(match self {
            Self::Or(parts) => Self::all(parts, Condition::Or)?,
            Self::And(parts) => Self::all(parts, Condition::And)?,
            Self::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => Condition::Not(Box::new(operand.condition()?)),
            Self::Binary {
                operator,
                left,
                right,
            } => {
                let compare = match operator {
                    BinaryOperator::Equal => Condition::Eq,
                    BinaryOperator::NotEqual => Condition::Ne,
                    BinaryOperator::Less => Condition::Lt,
                    BinaryOperator::LessOrEqual => Condition::Le,
                    BinaryOperator::Greater => Condition::Gt,
                    BinaryOperator::GreaterOrEqual => Condition::Ge,
                    _ => return self.effective_value(),
                };
                compare(left.value()?, right.value()?)
            }
            Self::In {
                value,
                negated,
                candidates,
            } => {
                let value = value.value()?;
                let candidates = candidates.iter().map(Self::value);
                let candidates = candidates.collect::<Lowered<_>>()?;
                if *negated {
                    Condition::NotIn { value, candidates }
                } else {
                    Condition::In { value, candidates }
                }
            }
            Self::BuiltIn(call) if call.is_condition() => call.condition()?,
            _ => return self.effective_value(),
        })
    }
    /// `IF` is what takes the effective boolean value of anything. An error stays one.
    fn effective_value(&self) -> Lowered<Condition> {
        let truth = |value| Truth::constant(value).map(BindExpr::Term);
        let value = BindExpr::If {
            condition: Box::new(self.value()?),
            then_branch: Box::new(truth(true)?),
            else_branch: Box::new(truth(false)?),
        };
        Ok(Condition::Eq(value, truth(true)?))
    }
    /// Combine the parts as a balanced tree, since a long list would make a deep one.
    /// The order stays the same, and the result does not depend on the grouping.
    fn all(
        parts: &[Self],
        combine: fn(Box<Condition>, Box<Condition>) -> Condition,
    ) -> Lowered<Condition> {
        match parts {
            [] => Err(LoweringErrorReason::Function(Function::If)),
            [part] => part.condition(),
            parts => {
                let (left, right) = parts.split_at(parts.len() / 2);
                Ok(combine(
                    Box::new(Self::all(left, combine)?),
                    Box::new(Self::all(right, combine)?),
                ))
            }
        }
    }
}
