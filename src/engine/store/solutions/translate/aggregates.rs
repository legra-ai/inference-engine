use super::{
    super::{
        plan::Operand,
        plan_grouping::{Aggregate, Argument, Grouping},
        slot::{Slot, Slots},
    },
    names::{Collected, Names, Translated},
};
use crate::{
    expressions::Expression,
    sparql_syntax::{
        Position, Variable,
        query::{self, AggregateKind, GroupKey, Value},
    },
};

impl Names {
    /// Read `GROUP BY`. The aggregates are added as long as [`Names::collected`] is there.
    pub fn keys(&mut self, keys: Option<&[GroupKey]>, pattern: &Slots) -> Translated<Slots> {
        let mut grouping = Grouping {
            is_always_there: keys.is_none(),
            ..Grouping::default()
        };
        let mut provided = pattern.clone();
        for key in keys.unwrap_or_default() {
            let slot = match &key.variable {
                Some(variable) if key.is_variable() => self.variable(variable),
                name => {
                    let value = self.value(key.position, &key.value, &provided)?;
                    let slot = match name {
                        Some(name) => self.assigned(key.position, name)?,
                        None => self.fresh(),
                    };
                    grouping.calculated.push((value, slot));
                    provided.insert(slot);
                    slot
                }
            };
            grouping.keys.push(slot);
        }
        let single: Slots = grouping.keys.iter().copied().collect();
        self.collected = Some(Collected {
            grouping,
            pattern: pattern | &self.given,
            single: single.clone(),
        });
        Ok(single)
    }
    /// The variable for the result of an aggregate.
    pub fn aggregate(
        &mut self,
        position: Position,
        aggregate: &query::Aggregate,
    ) -> Translated<Slot> {
        // The parser refuses it where there are no groups.
        let Some(mut collected) = self.collected.take() else {
            return Ok(self.fresh());
        };
        let argument = match &aggregate.argument {
            None => {
                let own = self.variables().map(|(_, slot)| slot);
                Argument::Solutions(
                    own.filter(|slot| collected.pattern.contains(slot))
                        .collect(),
                )
            }
            Some(value) => Argument::Value(self.argument(position, value, &mut collected)?),
        };
        let value = self.collect(
            &mut collected,
            &aggregate.kind,
            aggregate.distinct,
            argument,
        );
        self.collected = Some(collected);
        Ok(value)
    }
    fn argument(
        &mut self,
        position: Position,
        value: &Value,
        collected: &mut Collected,
    ) -> Translated<Slot> {
        let value = self.value(position, value, &collected.pattern)?;
        if let Expression::Operand(Operand::Variable(slot)) = value.expression {
            return Ok(slot);
        }
        let slot = self.fresh();
        collected.grouping.calculated.push((value, slot));
        Ok(slot)
    }
    fn collect(
        &mut self,
        collected: &mut Collected,
        kind: &AggregateKind,
        is_distinct: bool,
        argument: Argument,
    ) -> Slot {
        let mut known = collected.grouping.aggregates.iter();
        let is_same = |one: &&Aggregate| {
            one.kind == *kind && one.is_distinct == is_distinct && one.argument == argument
        };
        if let Some(known) = known.find(is_same) {
            return known.value;
        }
        self.datatypes.extend(kind.datatypes());
        let value = self.fresh();
        collected.grouping.aggregates.push(Aggregate {
            kind: kind.clone(),
            is_distinct,
            argument,
            value,
        });
        collected.single.insert(value);
        value
    }
    /// The variable, or `SAMPLE` of it where solutions are groups that do not have it as a key
    /// (SPARQL 1.2, 18.3.4.1).
    pub fn single(&mut self, variable: &Variable) -> Slot {
        let slot = self.variable(variable);
        let Some(mut collected) = self.collected.take() else {
            return slot;
        };
        let is_single = collected.single.contains(&slot) || !collected.pattern.contains(&slot);
        let slot = if is_single {
            slot
        } else {
            let argument = Argument::Value(slot);
            self.collect(&mut collected, &AggregateKind::Sample, false, argument)
        };
        self.collected = Some(collected);
        slot
    }
}
impl GroupKey {
    /// Whether it has no expression.
    fn is_variable(&self) -> bool {
        matches!(&self.value.expression, crate::sparql_syntax::Expression::Variable(own)
            if Some(own) == self.variable.as_ref())
    }
}
impl AggregateKind {
    /// Those that a calculated result can have. The others are terms of the solutions.
    const fn datatypes(&self) -> &'static [&'static str] {
        match self {
            Self::Count => &["integer"],
            Self::Sum | Self::Avg => &["integer", "decimal", "float", "double"],
            Self::GroupConcat { .. } => &["string"],
            Self::Min | Self::Max | Self::Sample => &[],
        }
    }
}
