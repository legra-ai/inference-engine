//! Whether a solution without a value for some variable can be left out, as a rule does.
use super::{ConstructError, ConstructQuery, PartKind, Pattern, condition::Unbound};
use crate::sparql_syntax::{AggregateFunction, PathPattern, Position, TriplePattern, Variable};
use std::collections::HashSet;

/// A group, the place in it that is looked at, and the group around it.
struct Place<'a, 'o> {
    pattern: &'a Pattern,
    index: usize,
    around: Option<&'o Place<'a, 'o>>,
}
/// Looks at each variable that a calculation can leave without a value. Without it, the rest of
/// the query has to give nothing: a `FILTER` drops the solution, or every triple of the template
/// needs the variable.
pub(super) struct UnboundCheck<'a> {
    /// `None` inside a `SELECT`, whose solutions are counted.
    head: Option<&'a [TriplePattern]>,
    /// The variables that have a value before the query starts.
    given: &'a HashSet<Variable>,
    /// Where a `BIND` is that counts only with a value.
    valued: &'a [Position],
}
impl<'a> UnboundCheck<'a> {
    pub fn of(
        query: &'a ConstructQuery,
        given: &'a HashSet<Variable>,
        valued: &'a [Position],
    ) -> Result<(), ConstructError> {
        let check = Self {
            head: Some(&query.head),
            given,
            valued,
        };
        check.pattern(&query.pattern, None)
    }
    fn pattern(
        &self,
        pattern: &'a Pattern,
        around: Option<&Place<'a, '_>>,
    ) -> Result<(), ConstructError> {
        for (index, part) in pattern.parts.iter().enumerate() {
            let place = Place {
                pattern,
                index,
                around,
            };
            match &part.kind {
                PartKind::Bind(bind)
                    if self.valued.contains(&part.position)
                        || bind.expression.always_has_value(&self.known(&place)) => {}
                PartKind::Bind(bind) => self.variable(&bind.variable, part.position, &place)?,
                PartKind::Base(inner) | PartKind::Nested(inner) => {
                    self.pattern(inner, Some(&place))?;
                }
                PartKind::Select(select) => {
                    Self {
                        head: None,
                        ..*self
                    }
                    .pattern(&select.pattern, None)?;
                    for aggregate in &select.projection.aggregates {
                        // Everything can be counted.
                        if aggregate.call.function != AggregateFunction::Count {
                            self.variable(&aggregate.variable, aggregate.position, &place)?;
                        }
                    }
                }
                PartKind::Triple(_)
                | PartKind::Path(_)
                | PartKind::Missing(_)
                | PartKind::Filter(_)
                | PartKind::Absent(_) => {}
            }
        }
        Ok(())
    }
    /// The variables that have a value at a place.
    fn known<'p>(&self, place: &Place<'p, '_>) -> HashSet<&'p Variable>
    where
        'a: 'p,
    {
        let mut known: HashSet<&Variable> = self.given.iter().collect();
        let mut next = Some(place);
        while let Some(place) = next {
            for part in &place.pattern.parts[..place.index] {
                part.visit_given(&mut |variable| {
                    known.insert(variable);
                });
            }
            next = place.around;
        }
        known
    }
    fn variable(
        &self,
        variable: &'a Variable,
        position: Position,
        place: &Place<'a, '_>,
    ) -> Result<(), ConstructError> {
        if self.gives_nothing_without(variable, place) {
            return Ok(());
        }
        let variable = variable.clone();
        Err(ConstructError::CanBeUnbound { position, variable })
    }
    fn gives_nothing_without(&self, variable: &'a Variable, place: &Place<'a, '_>) -> bool {
        let mut unbound = Unbound::from([variable]);
        let mut next = Some(place);
        while let Some(place) = next {
            for part in &place.pattern.parts[place.index + 1..] {
                match &part.kind {
                    // It can give the variable a value, and the solution another meaning.
                    PartKind::Triple(triple) if Self::uses(triple, &unbound) => return false,
                    PartKind::Path(path) if Self::has_end(&path.pattern, &unbound) => return false,
                    PartKind::Select(select) => {
                        let mut given = select.projection.variables.iter();
                        if given.any(|one| unbound.contains(one)) {
                            return false;
                        }
                    }
                    PartKind::Bind(bind) if bind.expression.fails_without(&unbound) => {
                        unbound.insert(&bind.variable);
                    }
                    _ => {}
                }
            }
            let mut parts = place.pattern.parts.iter();
            if parts.any(|part| {
                matches!(&part.kind, PartKind::Filter(one) if one.is_untrue_without(&unbound))
            }) {
                return true;
            }
            next = place.around;
        }
        let mut templates = self.head.into_iter().flatten();
        self.head.is_some() && templates.all(|template| Self::uses(template, &unbound))
    }
    fn uses(triple: &TriplePattern, unbound: &Unbound<'_>) -> bool {
        let mut uses = false;
        triple.visit_variables(&mut |variable| uses |= unbound.contains(variable));
        uses
    }
    fn has_end(path: &PathPattern, unbound: &Unbound<'_>) -> bool {
        let mut has = false;
        path.visit_variables(&mut |variable| has |= unbound.contains(variable));
        has
    }
}
