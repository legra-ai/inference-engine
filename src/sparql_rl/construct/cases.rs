//! Queries that go on without a value for some variables.
//!
//! A rule drops a solution if it cannot calculate a value, and a query keeps it without the value.
//! So such a query becomes several rules: one for the solutions with the value, and one for those
//! without it, which leaves out the triples that need it. Each solution belongs to one of them.
use super::{ConstructError, ConstructQuery, PartKind, Pattern, unbound::UnboundCheck};
use crate::sparql_rl::{Rule, Target};
use crate::sparql_syntax::{
    BinaryOperator, BuiltInCall, BuiltInFunction, Expression, Position, Variable,
};
use iri_rfc3987::Iri;
use std::collections::HashSet;

/// A query for some of its solutions.
#[derive(Clone)]
struct Case {
    query: ConstructQuery,
    /// Where a `BIND` is of which it only has the solutions with a value.
    // bounded: by the number of cases.
    valued: Vec<Position>,
}
impl Case {
    /// Each variable that can be without a value doubles the number of rules.
    const MOST: usize = 16;

    /// The solutions with a value for this variable of a `BIND`, and those without one. `None` if
    /// the variable has its value from something else.
    fn split(mut self, position: Position, variable: &Variable) -> Option<[Self; 2]> {
        let mut without = self.clone();
        // A sub-SELECT can give the variable a value that is no solution of the BIND.
        if self.query.pattern.selects(variable) || !without.query.pattern.leave_out(position) {
            return None;
        }
        without.query = without.query.without_values(std::slice::from_ref(variable));
        self.valued.push(position);
        Some([self, without])
    }
    /// All cases of a query, and the error for having only one.
    fn all(
        query: ConstructQuery,
        given: &HashSet<Variable>,
    ) -> Result<(Vec<Self>, Option<ConstructError>), ConstructError> {
        let mut first_problem = None;
        // bounded: `Case::MOST`, as is the other list.
        let mut open = vec![Self {
            query,
            valued: Vec::new(),
        }];
        let mut complete = Vec::new();
        while let Some(case) = open.pop() {
            let problem = match UnboundCheck::of(&case.query, given, &case.valued) {
                Ok(()) => {
                    complete.push(case);
                    continue;
                }
                Err(problem) => problem,
            };
            let parts = match &problem {
                ConstructError::CanBeUnbound { position, variable } => {
                    case.split(*position, variable)
                }
                _ => None,
            };
            let Some([with, without]) = parts else {
                return Err(first_problem.unwrap_or(problem));
            };
            if open.len() + complete.len() + 2 > Self::MOST {
                return Err(ConstructError::TooManyCases {
                    position: problem.position(),
                    limit: Self::MOST,
                });
            }
            first_problem.get_or_insert(problem);
            open.extend([without, with]);
        }
        Ok((complete, first_problem))
    }
}
impl Pattern {
    /// Whether a sub-`SELECT` gives this variable a value.
    fn selects(&self, variable: &Variable) -> bool {
        self.parts.iter().any(|part| match &part.kind {
            PartKind::Select(select) => {
                let results = select.projection.aggregates.iter();
                let results = results.map(|aggregate| &aggregate.variable);
                let mut given = select.projection.variables.iter().chain(results);
                given.any(|one| one == variable)
            }
            PartKind::Base(inner) | PartKind::Nested(inner) => inner.selects(variable),
            _ => false,
        })
    }
    /// Let the `BIND` at this place give no value.
    fn leave_out(&mut self, position: Position) -> bool {
        self.parts.iter_mut().any(|part| match &mut part.kind {
            PartKind::Bind(bind) if part.position == position => {
                part.kind = PartKind::Missing(bind.clone());
                true
            }
            PartKind::Base(inner) | PartKind::Nested(inner) => inner.leave_out(position),
            _ => false,
        })
    }
}
impl ConstructQuery {
    /// The rules that together say the same, for the nodes of a target if there is one.
    ///
    /// # Errors
    /// A part of the query that a rule cannot say.
    pub(crate) fn into_rules(
        self,
        name: Option<&Iri<String>>,
        target: Option<&Target>,
    ) -> Result<Vec<Rule>, ConstructError> {
        let mut given = HashSet::new();
        if let Some(target) = target {
            target.pattern.visit_variables(&mut |variable| {
                given.insert(variable.clone());
            });
        }
        let (cases, problem) = Case::all(self, &given)?;
        let mut rules = Vec::with_capacity(cases.len());
        for case in cases {
            // The first one has everything, and the others can be without any triple.
            if !rules.is_empty() && case.query.head.is_empty() {
                continue;
            }
            match (
                case.query.into_rule(name.cloned(), target.cloned()),
                &problem,
            ) {
                (Ok(rule), _) => rules.push(rule),
                // What cannot be said is the solution without a value.
                (Err(_), Some(problem)) if !rules.is_empty() => return Err(problem.clone()),
                (Err(error), _) => return Err(error),
            }
        }
        Ok(rules)
    }
}

impl Expression {
    /// Whether it has a value for each solution in which these variables have one.
    pub(super) fn always_has_value(&self, known: &HashSet<&Variable>) -> bool {
        match self {
            Self::Variable(variable) => known.contains(variable),
            Self::Iri(_) | Self::Literal(_) => true,
            Self::BuiltIn(call) => match call.function {
                BuiltInFunction::BNode => call.arguments.is_empty(),
                BuiltInFunction::Uuid
                | BuiltInFunction::StrUuid
                | BuiltInFunction::Now
                | BuiltInFunction::Bound => true,
                BuiltInFunction::Coalesce => {
                    let mut choices = call.arguments.iter();
                    choices.any(|choice| choice.always_has_value(known))
                }
                _ => false,
            },
            _ => false,
        }
    }
    /// The same expression, which has an error wherever it reads a variable without a value.
    pub(super) fn failing_for(self, is_missing: &impl Fn(&Variable) -> bool) -> Self {
        let mut fails = false;
        match &self {
            Self::Variable(variable) => fails = is_missing(variable),
            Self::Triple(triple) => {
                triple.visit_variables(&mut |variable| fails |= is_missing(variable));
            }
            _ => {}
        }
        if fails {
            // No operator adds truth values.
            let truth = || Box::new(Self::truth(false));
            return Self::Binary {
                operator: BinaryOperator::Add,
                left: truth(),
                right: truth(),
            };
        }
        self.with_parts(&mut |part| part.failing_for(is_missing))
    }
    /// Whether the expression has no value.
    pub(super) fn has_none(self) -> Self {
        let call = |function, arguments| {
            Self::BuiltIn(BuiltInCall {
                function,
                arguments,
                base: None,
            })
        };
        let is_iri = call(BuiltInFunction::IsIri, vec![self]);
        let choices = vec![is_iri, Self::truth(false), Self::truth(false)];
        let is_not = call(BuiltInFunction::If, choices);
        call(BuiltInFunction::Coalesce, vec![is_not, Self::truth(true)])
    }
}
