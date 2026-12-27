use super::{
    super::{
        plan::Plan,
        rows::WIDEST,
        slot::Slot,
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::sparql_syntax::query::{Duplicates, Prebound, Projection, Query, QueryForm, Select};
use std::sync::Arc;

impl Plan {
    /// Refuse what cannot be evaluated yet.
    pub fn of(query: &Query, prebound: &Prebound) -> Translated<Self> {
        let select = &query.select;
        select.check_modifiers()?;
        let mut names = Names::default();
        let columns: Vec<_> = prebound.columns.iter().map(|v| names.variable(v)).collect();
        let fixed = prebound.constants.iter().map(|(variable, term)| {
            let slot = names.variable(variable);
            (slot, names.constant(term.clone()))
        });
        let fixed: Vec<_> = fixed.collect();
        names.given = columns.iter().copied().collect();
        names.given.extend(fixed.iter().map(|(slot, _)| *slot));

        let group = names.group(select.position, &select.pattern)?;
        let mut provided = group.provided.clone();
        let table = select.table.as_ref();
        let table = table.map(|table| names.table(table)).transpose()?;
        provided.extend(table.iter().flat_map(|table| &table.columns));
        let mut calculated = Vec::new();
        let mut projection = Vec::new();
        match (&query.form, &select.projection) {
            (QueryForm::Construct(_), _) => {
                return Err(UnsupportedQuery {
                    position: select.position,
                    construct: Construct::Named("CONSTRUCT"),
                });
            }
            (QueryForm::Ask, _) => {}
            (QueryForm::Select, Projection::All) => {
                let all = names.variables();
                let all = all.filter(|(_, slot)| provided.contains(slot));
                projection = all.map(|(name, slot)| (name.clone(), slot)).collect();
                projection.sort_by_key(|(_, slot): &(_, Slot)| *slot);
            }
            (QueryForm::Select, Projection::Some(all)) => {
                for one in all {
                    let slot = names.variable(&one.variable);
                    if let Some(value) = &one.value {
                        let value = names.value(one.position, value, &provided)?;
                        calculated.push((value, slot));
                        provided.insert(slot);
                    }
                    projection.push((one.variable.clone(), slot));
                }
            }
        }
        let mut mentioned = provided.clone();
        for (value, _) in &calculated {
            mentioned.append(&mut value.mentioned());
        }
        let answers = calculated.iter().map(|(value, _)| value.exists.len());
        let answers = answers.max().unwrap_or(0);
        names.check_width(select.position, &provided, &mentioned, answers)?;
        if projection.len() >= WIDEST {
            return Err(UnsupportedQuery {
                position: select.position,
                construct: Construct::TooManyVariables { most: WIDEST - 2 },
            });
        }
        Ok(Self {
            group: Arc::new(group),
            calculated,
            table,
            projection,
            terms: names.terms,
            properties: names.properties,
            columns,
            fixed,
        })
    }
}
impl Select {
    fn check_modifiers(&self) -> Translated<()> {
        let refused = |position, name| {
            Err(UnsupportedQuery {
                position,
                construct: Construct::Named(name),
            })
        };
        if let Some(key) = self.keys.iter().flatten().next() {
            return refused(key.position, "GROUP BY");
        }
        for (is_used, name) in [
            (self.duplicates == Duplicates::Remove, "DISTINCT"),
            (!self.having.is_empty(), "HAVING"),
            (!self.order.is_empty(), "ORDER BY"),
            (self.offset > 0, "OFFSET"),
            (self.limit.is_some(), "LIMIT"),
        ] {
            if is_used {
                return refused(self.position, name);
            }
        }
        Ok(())
    }
}
