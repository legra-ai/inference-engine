use super::LoweringErrorReason;
use super::casts::Cast;
use super::symbols::Atoms;
use crate::sparql_syntax::{
    BinaryOperator, Expression, PredicatePattern, TermPattern, TriplePattern, UnaryOperator,
};
use datalog_structural_model::{BindExpr, ConstantSymbol, Term, TripleTermFunction};
use iri_rfc3987::Iri;

pub(super) type Lowered<T> = Result<T, LoweringErrorReason>;

impl Expression {
    /// The same expression in the shared model, for whoever calculates it outside of a rule.
    #[cfg(feature = "engine")]
    pub(crate) fn in_shared_model(&self) -> Lowered<BindExpr> {
        self.value()
    }
    /// The expression for its value.
    pub(super) fn value(&self) -> Lowered<BindExpr> {
        Ok(match self {
            Self::Variable(variable) => BindExpr::Term(Term::Variable(variable.into())),
            Self::Iri(iri) => Self::constant(iri),
            Self::Literal(literal) => BindExpr::Term(Atoms::literal(literal)),
            Self::Triple(triple) => Self::triple(triple)?,
            Self::Unary {
                operator: UnaryOperator::Plus,
                operand,
            } => BindExpr::Pos(Box::new(operand.value()?)),
            Self::Unary {
                operator: UnaryOperator::Minus,
                operand,
            } => BindExpr::Neg(Box::new(operand.value()?)),
            Self::Binary {
                operator,
                left,
                right,
            } => {
                let combine = match operator {
                    BinaryOperator::Add => BindExpr::Add,
                    BinaryOperator::Subtract => BindExpr::Sub,
                    BinaryOperator::Multiply => BindExpr::Mul,
                    BinaryOperator::Divide => BindExpr::Div,
                    _ => return self.truth_value(),
                };
                combine(Box::new(left.value()?), Box::new(right.value()?))
            }
            Self::Or(_) | Self::And(_) | Self::In { .. } | Self::Unary { .. } => {
                return self.truth_value();
            }
            Self::BuiltIn(call) if call.is_condition() => return self.truth_value(),
            Self::BuiltIn(call) => call.value()?,
            Self::Function { name, arguments } => {
                let Some(cast) = Cast::named(name) else {
                    return Err(LoweringErrorReason::CustomFunction(name.clone()));
                };
                let [argument] = arguments.as_slice() else {
                    return Err(LoweringErrorReason::CastArguments {
                        datatype: name.clone(),
                        found: arguments.len(),
                    });
                };
                cast.of(argument.value()?)
            }
        })
    }
    pub(super) fn constant(iri: &Iri<String>) -> BindExpr {
        BindExpr::Term(Term::Constant(ConstantSymbol::new(iri.as_str())))
    }
    fn truth_value(&self) -> Lowered<BindExpr> {
        Ok(BindExpr::Boolean(Box::new(self.condition()?)))
    }
    fn triple(triple: &TriplePattern) -> Lowered<BindExpr> {
        let predicate = match &triple.predicate {
            PredicatePattern::Variable(variable) => BindExpr::Term(Term::Variable(variable.into())),
            PredicatePattern::Iri(iri) => Self::constant(iri),
        };
        let triple = TripleTermFunction::triple(
            Self::part(&triple.subject)?,
            predicate,
            Self::part(&triple.object)?,
        );
        Ok(BindExpr::TripleTermFunction(triple))
    }
    fn part(term: &TermPattern) -> Lowered<BindExpr> {
        Ok(match term {
            TermPattern::Variable(variable) => BindExpr::Term(Term::Variable(variable.into())),
            TermPattern::Iri(iri) => Self::constant(iri),
            TermPattern::Literal(literal) => BindExpr::Term(Atoms::literal(literal)),
            // The grammar has no blank nodes in expressions. A body has them as variables.
            TermPattern::BlankNode(node) => BindExpr::Term(Term::Variable(node.into())),
            TermPattern::Triple(triple) => Self::triple(triple)?,
        })
    }
}
