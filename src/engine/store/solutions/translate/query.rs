use super::{
    super::{
        plan::{Calculation, Operand, Plan, Select, Slice, SortKey},
        plan_construct::Template,
        rows::WIDEST,
        slot::{Slot, Slots},
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::expressions::Expression;
use crate::sparql_syntax::Position;
use crate::sparql_syntax::query::{self, Duplicates, Prebound, Projection, Query, QueryForm};
use std::sync::Arc;

impl Plan {
    /// Refuse what cannot be evaluated yet.
    ///
    /// New terms belong to a rule, which has a number. Only a rule can read the input alone.
    pub fn of(query: &Query, prebound: &Prebound, rule: Option<usize>) -> Translated<Self> {
        let mut names = Names::default();
        names.rule = rule.unwrap_or_default();
        names.has_base = rule.is_some();
        let columns: Vec<_> = prebound.columns.iter().map(|v| names.variable(v)).collect();
        let fixed = prebound.constants.iter().map(|(variable, term)| {
            let slot = names.variable(variable);
            (slot, names.constant(term.clone()))
        });
        let fixed: Vec<_> = fixed.collect();
        names.given = columns.iter().copied().collect();
        names.given.extend(fixed.iter().map(|(slot, _)| *slot));
        names.columns = columns.iter().copied().collect();
        let (select, template) = match &query.form {
            QueryForm::Construct(triples) => names.construct(&query.select, triples)?,
            QueryForm::Ask | QueryForm::Select => {
                (names.select(&query.select)?, Template::default())
            }
        };
        Ok(Self {
            select,
            template,
            terms: names.terms,
            properties: names.properties,
            datatypes: names.datatypes,
            reads_input: names.reads_input,
            columns,
            fixed,
        })
    }
}
impl Names {
    pub fn select(&mut self, select: &query::Select) -> Translated<Select> {
        let around = (self.collected.take(), self.same_solution.take());
        let translated = self.own_select(select);
        (self.collected, self.same_solution) = around;
        translated
    }
    fn own_select(&mut self, select: &query::Select) -> Translated<Select> {
        let position = select.position;
        let group = self.group(position, &select.pattern)?;
        let mut provided = group.provided.clone();
        let mut translated = Select {
            group: Arc::new(group),
            is_distinct: select.duplicates == Duplicates::Remove,
            slice: (select.offset > 0 || select.limit.is_some()).then(|| Slice {
                offset: select.offset,
                limit: select.limit.unwrap_or(u64::MAX),
            }),
            ..Select::default()
        };
        if select.has_groups() {
            provided = self.keys(select.keys.as_deref(), &provided)?;
            self.same_solution = None;
        }
        for value in &select.having {
            translated
                .having
                .push(self.value(position, value, &provided)?);
        }
        if let Some(table) = &select.table {
            let table = self.table(table)?;
            self.provide(&table.columns, &mut provided);
            self.same_solution = None;
            translated.table = Some(table);
        }
        match &select.projection {
            Projection::All => {
                let all = self.variables();
                let all = all.filter(|(_, slot)| provided.contains(slot));
                translated.projection = all.map(|(name, slot)| (name.clone(), slot)).collect();
                translated.projection.sort_by_key(|(_, slot)| *slot);
            }
            Projection::Some(all) => {
                for one in all {
                    let slot = if let Some(value) = &one.value {
                        let value = self.value(one.position, value, &provided)?;
                        let slot = self.assigned(one.position, &one.variable)?;
                        translated.calculated.push((value, slot));
                        self.provide(&[slot], &mut provided);
                        slot
                    } else {
                        self.variable(&one.variable)
                    };
                    translated.projection.push((one.variable.clone(), slot));
                }
            }
        }
        for key in &select.order {
            let value = self.value(position, &key.value, &provided)?;
            let slot = match &value.expression {
                Expression::Operand(Operand::Variable(slot)) => *slot,
                _ => {
                    let slot = self.fresh();
                    translated.ordered_by.push((value, slot));
                    slot
                }
            };
            translated.order.push(SortKey {
                slot,
                descending: key.descending,
            });
        }
        translated.grouping = self.collected.take().map(|collected| collected.grouping);
        self.check_select(position, &translated, &provided)?;
        Ok(translated)
    }
    /// Later expressions can read these variables.
    fn provide(&mut self, slots: &[Slot], provided: &mut Slots) {
        provided.extend(slots);
        if let Some(collected) = &mut self.collected {
            collected.single.extend(slots);
        }
    }
    /// Refuse what has no room in a row: the solutions of the pattern with the arguments of the
    /// aggregates, those of the query itself, and what is sorted.
    fn check_select(
        &self,
        position: Position,
        select: &Select,
        provided: &Slots,
    ) -> Translated<()> {
        let most = |values: &mut dyn Iterator<Item = &Calculation>| {
            values.map(Calculation::added).max().unwrap_or(0)
        };
        let calculated = select.calculated.iter().chain(&select.ordered_by);
        let calculated = calculated.map(|(value, _)| value).chain(&select.having);
        let answers = most(&mut { calculated });
        let mut provided = provided.clone();
        provided.extend(select.ordered_by.iter().map(|(_, slot)| *slot));
        let mut mentioned = select.mentioned();
        if let Some(grouping) = &select.grouping {
            let own = grouping.calculated.iter().map(|(_, slot)| *slot);
            let before = select.group.provided.iter().copied().chain(own).collect();
            let answers = most(&mut grouping.calculated.iter().map(|(value, _)| value));
            // One more for the place of a value.
            self.check_width(position, &before, &grouping.mentioned(), answers + 1)?;
            provided.extend(grouping.aggregates.iter().map(|aggregate| aggregate.value));
            mentioned = &mentioned & &provided;
        }
        self.check_width(position, &provided, &mentioned, answers)?;
        let sorted: Slots = select.order.iter().map(|key| key.slot).collect();
        if (&sorted | &select.projected()).len() + 2 > WIDEST {
            return Err(UnsupportedQuery {
                position,
                construct: Construct::TooManyVariables { most: WIDEST - 2 },
            });
        }
        Ok(())
    }
}
