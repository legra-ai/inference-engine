use super::{
    super::{
        plan::{Plan, Select, Slice},
        rows::WIDEST,
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::sparql_syntax::query::{self, Duplicates, Prebound, Projection, Query, QueryForm};
use std::sync::Arc;

impl Plan {
    /// Refuse what cannot be evaluated yet.
    pub fn of(query: &Query, prebound: &Prebound) -> Translated<Self> {
        if matches!(query.form, QueryForm::Construct(_)) {
            return Err(UnsupportedQuery {
                position: query.select.position,
                construct: Construct::Named("CONSTRUCT"),
            });
        }
        let mut names = Names::default();
        let columns: Vec<_> = prebound.columns.iter().map(|v| names.variable(v)).collect();
        let fixed = prebound.constants.iter().map(|(variable, term)| {
            let slot = names.variable(variable);
            (slot, names.constant(term.clone()))
        });
        let fixed: Vec<_> = fixed.collect();
        names.given = columns.iter().copied().collect();
        names.given.extend(fixed.iter().map(|(slot, _)| *slot));
        Ok(Self {
            select: names.select(&query.select)?,
            terms: names.terms,
            properties: names.properties,
            columns,
            fixed,
        })
    }
}
impl Names {
    pub fn select(&mut self, select: &query::Select) -> Translated<Select> {
        select.check_modifiers()?;
        let group = self.group(select.position, &select.pattern)?;
        let mut provided = group.provided.clone();
        let table = select.table.as_ref();
        let table = table.map(|table| self.table(table)).transpose()?;
        provided.extend(table.iter().flat_map(|table| &table.columns));
        let mut translated = Select {
            group: Arc::new(group),
            table,
            is_distinct: select.duplicates == Duplicates::Remove,
            slice: (select.offset > 0 || select.limit.is_some()).then(|| Slice {
                offset: select.offset,
                limit: select.limit.unwrap_or(u64::MAX),
            }),
            ..Select::default()
        };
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
                        provided.insert(slot);
                        slot
                    } else {
                        self.variable(&one.variable)
                    };
                    translated.projection.push((one.variable.clone(), slot));
                }
            }
        }
        let answers = translated.calculated.iter();
        let answers = answers.map(|(value, _)| value.exists.len()).max();
        let mentioned = translated.mentioned();
        self.check_width(select.position, &provided, &mentioned, answers.unwrap_or(0))?;
        if translated.projection.len() >= WIDEST {
            return Err(UnsupportedQuery {
                position: select.position,
                construct: Construct::TooManyVariables { most: WIDEST - 2 },
            });
        }
        Ok(translated)
    }
}
impl query::Select {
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
            (!self.having.is_empty(), "HAVING"),
            (!self.order.is_empty(), "ORDER BY"),
        ] {
            if is_used {
                return refused(self.position, name);
            }
        }
        Ok(())
    }
}
