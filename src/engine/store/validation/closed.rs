//! The properties that values have and must not have.
use super::{
    Check, Output,
    by_types::TypeReader,
    output::{Applied, Asked, Found, RefusedRow, Rows},
    pass::{Pass, Range},
    shape_use::ShapeUse,
};
use crate::engine::store::{
    key::{KeyRange, Order},
    run::Copied,
    tasks::Tasks,
};
use std::{io, sync::Arc};

impl Pass {
    /// Look at all statements about the values of closed shapes.
    pub async fn test_closed(self: &Arc<Self>) -> io::Result<()> {
        let values = Output::take(&self.output.closed).await?;
        let parts = Self::parts(&values, 1).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone().test_closed_part(values.clone(), range)
        });
        while tasks.next().await?.is_some() {}
        self.count_refused().await
    }
    /// Several values can have the same property and object, and each is a result.
    async fn count_refused(&self) -> io::Result<()> {
        let mut found = self.found();
        let mut waiting: Option<RefusedRow> = None;
        let settle = |row: Option<RefusedRow>, found: &mut Found<'_>| {
            if let Some([shape, place, focus, property, object, _, times]) = row {
                let asked = Asked {
                    shape: ShapeUse::from_number(shape),
                    place,
                    node: Applied { focus, times },
                };
                found.violated_at(asked, property, object);
            }
        };
        let mut rows = Output::take(&self.output.refused).await?.cursor();
        while let Some(rows) = rows.next().await? {
            for row in rows {
                match &mut waiting {
                    Some(known) if known[..5] == row[..5] => {
                        known[6] = known[6].saturating_add(row[6]);
                    }
                    _ => settle(waiting.replace(*row), &mut found),
                }
            }
            found.hand_over(&self.output).await?;
        }
        settle(waiting, &mut found);
        found.finish(&self.output).await
    }
    async fn test_closed_part(self: Arc<Self>, values: Rows<5>, range: Range<5>) -> io::Result<()> {
        let mut found = self.found();
        // bounded: the runs of a view.
        let mut statements = Vec::with_capacity(self.runs.len());
        for run in &self.runs {
            let by_subject = Copied {
                order: Order::Spo,
                predicate: None,
            };
            let run = run.ordered(&self.env, by_subject).await?;
            statements.push(run.range(KeyRange::ALL));
        }
        let mut types = TypeReader::open(&self).await?;
        let mut last = None;
        let mut rows = values.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let value = rows[0][0];
                let about = KeyRange::prefix(&[value]);
                // The rows of a value can go on in the next block.
                let again = last.replace(value) == Some(value);
                let by_types = rows.iter().any(|[_, shape, place, ..]| {
                    let planned = self.plan.shape(ShapeUse::from_number(*shape));
                    matches!(planned.checks[*place as usize], Check::ClosedByTypes(_))
                });
                if by_types {
                    types.turn_to(value, again).await?;
                }
                for statements in &mut statements {
                    if again {
                        statements.restart(KeyRange {
                            last: KeyRange::ALL.last,
                            ..about
                        });
                    }
                    while let Some(keys) = statements.seek(&about.first).await? {
                        let count = keys.partition_point(|key| *key <= about.last);
                        if count == 0 {
                            break;
                        }
                        for [_, property, object] in keys[..count].iter().map(|key| key.fields()) {
                            for [_, shape, place, focus, times] in rows {
                                let asked = Asked {
                                    shape: ShapeUse::from_number(*shape),
                                    place: *place,
                                    node: Applied {
                                        focus: *focus,
                                        times: *times,
                                    },
                                };
                                let planned = self.plan.shape(asked.shape);
                                let is_allowed = match &planned.checks[*place as usize] {
                                    Check::Closed(allowed) => allowed.contains(&property),
                                    Check::ClosedByTypes(allowed) => {
                                        allowed.contains(&property) || types.allows(property)
                                    }
                                    _ => true,
                                };
                                if !is_allowed {
                                    // A node says the same only once, and so does a node shape.
                                    if !asked.shape.reports() || planned.is_of_node() {
                                        found.violated_at(asked, property, object);
                                    } else {
                                        let row = [
                                            *shape, *place, *focus, property, object, value, *times,
                                        ];
                                        found.refused.push(row);
                                    }
                                }
                            }
                        }
                        statements.consume(count);
                        found.hand_over(&self.output).await?;
                    }
                }
            }
        }
        found.finish(&self.output).await
    }
}
