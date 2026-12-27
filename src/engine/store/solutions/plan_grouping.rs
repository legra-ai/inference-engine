//! The groups of a query, as their evaluation needs them.
use super::{
    plan::Calculation,
    slot::{Slot, Slots},
};
use crate::sparql_syntax::query::AggregateKind;

// bounded: as everything here, by the text of one query.
#[derive(Debug, Default)]
pub(super) struct Grouping {
    /// The keys and arguments that are expressions, in order.
    pub calculated: Vec<(Calculation, Slot)>,
    pub keys: Vec<Slot>,
    pub aggregates: Vec<Aggregate>,
    /// Without `GROUP BY` there is one group, also if there is no solution.
    pub is_always_there: bool,
}
#[derive(Debug)]
pub(super) struct Aggregate {
    pub kind: AggregateKind,
    pub is_distinct: bool,
    pub argument: Argument,
    /// The variable that gets the result.
    pub value: Slot,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Argument {
    /// `*`, with the variables of the solutions.
    Solutions(Slots),
    Value(Slot),
}
/// What some aggregates read together.
#[derive(Debug)]
pub(super) struct Pass {
    pub argument: Argument,
    pub is_distinct: bool,
    /// Whether some of them need the texts of the terms, and these in order.
    pub reads_text: bool,
    pub has_order: bool,
}
impl Pass {
    pub fn serves(&self, aggregate: &Aggregate) -> bool {
        self.argument == aggregate.argument && self.is_distinct == aggregate.is_distinct
    }
}
impl Grouping {
    /// Every variable that it reads.
    pub fn mentioned(&self) -> Slots {
        let mut slots: Slots = self.keys.iter().copied().collect();
        for (value, _) in &self.calculated {
            slots.append(&mut value.mentioned());
        }
        for aggregate in &self.aggregates {
            match &aggregate.argument {
                Argument::Solutions(all) if aggregate.is_distinct => slots.extend(all),
                Argument::Solutions(_) => {}
                Argument::Value(slot) => {
                    slots.insert(*slot);
                }
            }
        }
        slots
    }
    /// The variables that aggregates read.
    pub fn arguments(&self) -> Slots {
        let arguments = self.aggregates.iter();
        let arguments = arguments.filter_map(|aggregate| match aggregate.argument {
            Argument::Value(slot) => Some(slot),
            Argument::Solutions(_) => None,
        });
        arguments.collect()
    }
    pub fn passes(&self) -> Vec<Pass> {
        let mut passes: Vec<Pass> = Vec::new();
        for aggregate in &self.aggregates {
            let reads_text = aggregate.kind != AggregateKind::Count;
            let has_order = matches!(aggregate.kind, AggregateKind::GroupConcat { .. });
            if let Some(pass) = passes.iter_mut().find(|pass| pass.serves(aggregate)) {
                pass.reads_text |= reads_text;
                pass.has_order |= has_order;
            } else {
                passes.push(Pass {
                    argument: aggregate.argument.clone(),
                    is_distinct: aggregate.is_distinct,
                    reads_text,
                    has_order,
                });
            }
        }
        passes
    }
}
