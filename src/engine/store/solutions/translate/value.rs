use super::{
    super::{
        plan::{Calculation, Exists, Operand},
        slot::Slots,
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::{
    expressions::{Translator, UnsupportedExpression},
    reasoning::RuleConstant,
    sparql_syntax::{
        BuiltInCall, BuiltInFunction, Expression, Position, Variable,
        query::{ComputedKind, Value},
    },
};
use datalog_structural_model::Term as SharedTerm;
use iri_rfc3987::Iri;
use rdf_structural_model::{Subject, Term, Triple};
use std::{collections::HashMap, sync::Arc};

impl Names {
    /// An expression for solutions with these variables.
    pub fn value(
        &mut self,
        position: Position,
        value: &Value,
        provided: &Slots,
    ) -> Translated<Calculation> {
        let refused = |construct| UnsupportedQuery {
            position,
            construct,
        };
        use BuiltInFunction as F;
        if let Some(function) = value.expression.calls(&[F::Rand, F::Uuid, F::StrUuid]) {
            return Err(refused(Construct::Named(function.keyword())));
        }
        // What the names of the shared expression stand for.
        // bounded: by the text of the expression.
        let mut operands = HashMap::new();
        let mut exists = Vec::new();
        // These have solutions of their own.
        let same_solution = self.same_solution.take();
        for part in &value.computed {
            let group = match &part.kind {
                ComputedKind::Exists(group) => group,
                ComputedKind::Aggregate(aggregate) => {
                    let value = self.aggregate(part.position, aggregate)?;
                    operands.insert(part.variable.name().to_owned(), Operand::Variable(value));
                    continue;
                }
            };
            let mut inside = &self.outside | &self.outer;
            inside.extend(provided);
            let before = std::mem::replace(&mut self.outside, inside);
            // What is in it has groups of its own.
            let collected = self.collected.take();
            let group = self.group(part.position, group);
            self.collected = collected;
            self.outside = before;
            let answer = self.fresh();
            let group = Arc::new(group?);
            operands.insert(part.variable.name().to_owned(), Operand::Bound(answer));
            exists.push(Exists { answer, group });
        }
        self.same_solution = same_solution;
        value.expression.visit_variables(&mut |variable| {
            let slot = || Operand::Variable(self.single(variable));
            operands
                .entry(variable.name().to_owned())
                .or_insert_with(slot);
        });
        let expression = value
            .expression
            .with_names_for_bound(&mut |variable, name| {
                operands.insert(name, Operand::Bound(self.single(variable)));
            });
        let shared = expression
            .in_shared_model()
            .map_err(|reason| refused(Construct::Expression(reason.to_string())))?;
        let mut translator = Translator(|term: &SharedTerm| match term {
            SharedTerm::Variable(name) => operands.get(name.as_str()).cloned().ok_or(()),
            SharedTerm::Constant(symbol) => {
                let constant = RuleConstant::of(symbol).ok();
                constant.and_then(|c| c.term()).ok_or(())
            }
            SharedTerm::TripleTerm(atom) => {
                let constant = RuleConstant::quoted(atom).ok().flatten();
                constant.and_then(|c| c.term()).ok_or(())
            }
            // Skolem terms, and kinds that a newer model adds.
            _ => Err(()),
        });
        let mut expression = translator.value(&shared).map_err(|error| {
            refused(match error {
                UnsupportedExpression::Feature(feature) => {
                    Construct::Expression(format!("{feature:?} is not supported in expressions"))
                }
                UnsupportedExpression::Operand(()) => Construct::Named("this term"),
            })
        })?;
        self.datatypes.extend(expression.datatypes());
        let mut naming = None;
        if value.expression.calls(&[F::BNode]).is_some() {
            let own = naming.insert(match self.same_solution.take() {
                Some(own) => own,
                None => self.naming(provided),
            });
            self.made.same_solutions(own.place);
            self.same_solution = Some(own.clone());
            expression.own_new_terms(self.rule, &mut self.made, &own.solution());
        }
        Ok(Calculation {
            expression,
            exists,
            naming,
        })
    }
}
impl RuleConstant {
    fn term(&self) -> Option<Operand> {
        self.rdf_term().map(Operand::Constant)
    }
    fn rdf_term(&self) -> Option<Term> {
        Some(match self {
            Self::Iri(iri) => Term::Iri(Iri::parse(iri.as_str()).ok()?.to_owned()),
            Self::Literal(literal) => Term::Literal(literal.clone()),
            Self::Triple(parts) => {
                let [subject, predicate, object] = parts.each_ref().map(Self::rdf_term);
                let Term::Iri(predicate) = predicate? else {
                    return None;
                };
                let subject = Subject::try_from(subject?).ok()?;
                Term::Triple(Box::new(Triple::new(subject, predicate, object?)))
            }
            // No expression can have one.
            Self::BlankNode(_) => return None,
        })
    }
}
impl Expression {
    /// The first one of these functions that is in it.
    fn calls(&self, functions: &[BuiltInFunction]) -> Option<BuiltInFunction> {
        let mut found = None;
        self.visit(&mut |part| {
            if let Self::BuiltIn(BuiltInCall { function, .. }) = part
                && functions.contains(function)
            {
                found = found.or(Some(*function));
            }
        });
        found
    }
    /// The same with a variable instead of each `BOUND`. `name` hears what each is for.
    fn with_names_for_bound(&self, name: &mut impl FnMut(&Variable, String)) -> Self {
        let mut all = |parts: &[Self]| {
            let parts = parts.iter().map(|part| part.with_names_for_bound(name));
            // bounded: by the text of the expression.
            parts.collect::<Vec<_>>()
        };
        match self {
            Self::Variable(_) | Self::Iri(_) | Self::Literal(_) | Self::Triple(_) => self.clone(),
            Self::BuiltIn(BuiltInCall {
                function: BuiltInFunction::Bound,
                arguments,
                ..
            }) if let [Self::Variable(variable)] = arguments.as_slice() => {
                // No text can name such a variable.
                let bound = format!("bound {}", variable.name());
                name(variable, bound.clone());
                Self::Variable(Variable::new(bound))
            }
            Self::Or(parts) => Self::Or(all(parts)),
            Self::And(parts) => Self::And(all(parts)),
            Self::BuiltIn(call) => Self::BuiltIn(BuiltInCall {
                arguments: all(&call.arguments),
                ..call.clone()
            }),
            Self::Function { name, arguments } => Self::Function {
                name: name.clone(),
                arguments: all(arguments),
            },
            Self::Unary { operator, operand } => Self::Unary {
                operator: *operator,
                operand: Box::new(operand.with_names_for_bound(name)),
            },
            Self::Binary {
                operator,
                left,
                right,
            } => Self::Binary {
                operator: *operator,
                left: Box::new(left.with_names_for_bound(name)),
                right: Box::new(right.with_names_for_bound(name)),
            },
            Self::In {
                value,
                negated,
                candidates,
            } => Self::In {
                negated: *negated,
                candidates: all(candidates),
                value: Box::new(value.with_names_for_bound(name)),
            },
        }
    }
}
