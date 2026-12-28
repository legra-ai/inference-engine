//! Property paths that lead from a node to a set of others in one step.
use super::{
    ConstructError, ConstructQuery, Part, PartKind, Pattern, SubSelect, UnsupportedSparql,
};
use crate::sparql_syntax::{AggregateFunction, BuiltInCall, BuiltInFunction, Expression, Variable};

type Translated<T> = Result<T, ConstructError>;

impl ConstructQuery {
    /// Say `!` in other words. Its solutions are a set: two nodes are one solution, however many
    /// properties lead from one to the other (SPARQL 1.2, "Evaluation of NegatedPropertySet").
    /// Where nothing counts solutions, a triple pattern with a filter for its predicate finds the
    /// same facts, and faster.
    pub(in crate::sparql_rl) fn with_steps(
        mut self,
        predicate: &mut impl FnMut() -> Variable,
    ) -> Translated<Self> {
        let mut counts = self.pattern.makes_terms();
        for template in &self.head {
            template.visit_blank_nodes(&mut |_| counts = true);
        }
        self.pattern = self.pattern.with_steps(counts, predicate)?;
        Ok(self)
    }
}
impl Pattern {
    /// Whether each solution gets a term of its own.
    fn makes_terms(&self) -> bool {
        self.parts.iter().any(|part| match &part.kind {
            PartKind::Filter(expression) => expression.makes_terms(),
            PartKind::Bind(bind) | PartKind::Missing(bind) => bind.expression.makes_terms(),
            PartKind::Nested(inner) | PartKind::Base(inner) => inner.makes_terms(),
            PartKind::Triple(_) | PartKind::Path(_) | PartKind::Absent(_) | PartKind::Select(_) => {
                false
            }
        })
    }
    /// `counts` says whether it matters how often a solution comes.
    fn with_steps(
        self,
        counts: bool,
        predicate: &mut impl FnMut() -> Variable,
    ) -> Translated<Self> {
        // bounded: `RuleLimits::body_elements`, as the filters.
        let mut parts = Vec::with_capacity(self.parts.len());
        // Between patterns they would split the block that a blank node is in.
        let mut filters = Vec::new();
        for Part { position, kind } in self.parts {
            if !matches!(kind, PartKind::Triple(_) | PartKind::Path(_)) {
                parts.append(&mut filters);
            }
            let kind = match kind {
                PartKind::Path(path)
                    if path.pattern.is_negated() && counts && path.pattern.has_triple_term() =>
                {
                    let part = UnsupportedSparql::PathTerm;
                    return Err(ConstructError::unsupported(position, part));
                }
                PartKind::Path(path) if path.pattern.is_negated() && !counts => {
                    let step = path.pattern.parts(predicate());
                    let step = step.map_err(|part| ConstructError::unsupported(position, part))?;
                    for kind in step {
                        match kind {
                            PartKind::Filter(_) => filters.push(Part { position, kind }),
                            _ => parts.push(Part { position, kind }),
                        }
                    }
                    continue;
                }
                PartKind::Absent(inner) => PartKind::Absent(inner.with_steps(false, predicate)?),
                PartKind::Base(inner) => PartKind::Base(inner.with_steps(counts, predicate)?),
                PartKind::Nested(inner) => PartKind::Nested(inner.with_steps(counts, predicate)?),
                PartKind::Select(select) => {
                    let counts = select.counts();
                    let pattern = select.pattern.with_steps(counts, predicate)?;
                    PartKind::Select(SubSelect { pattern, ..select })
                }
                kind => kind,
            };
            parts.push(Part { position, kind });
        }
        parts.append(&mut filters);
        Ok(Self { parts })
    }
}
impl SubSelect {
    /// Whether it matters how often a solution of its pattern comes.
    fn counts(&self) -> bool {
        let mut aggregates = self.projection.aggregates.iter();
        aggregates.any(|one| {
            let is_choice = matches!(
                one.call.function,
                AggregateFunction::Min | AggregateFunction::Max
            );
            !one.call.distinct && !is_choice
        }) || self.pattern.makes_terms()
    }
}
impl Expression {
    /// Whether it makes a blank node.
    pub(super) fn makes_blank_nodes(&self) -> bool {
        let mut makes = false;
        self.visit(&mut |part| {
            makes |= matches!(part, Self::BuiltIn(call) if call.function == BuiltInFunction::BNode);
        });
        makes
    }
    /// Whether it has another value for each solution.
    fn makes_terms(&self) -> bool {
        let mut makes = false;
        self.visit(&mut |part| {
            makes |= matches!(
                part,
                Self::BuiltIn(BuiltInCall {
                    function: BuiltInFunction::Uuid
                        | BuiltInFunction::StrUuid
                        | BuiltInFunction::BNode,
                    ..
                })
            );
        });
        makes
    }
}
