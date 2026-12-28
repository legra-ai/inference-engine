//! Constraints whose expression gives the shapes that a value has to conform to.
//!
//! Which shapes these are is only known now, so a pass of its own decides about the values.
use super::{
    answers::{Answer, Answers},
    expressions::PlannedNodes,
    failure::Cause,
    output::QueriedRow,
    pass::Pass,
    queries::PlannedQuery,
    shape_use::ShapeUse,
};
use crate::{
    engine::{
        id::Id,
        store::{Env, paths::PairSession},
    },
    shacl::{EvaluationFailure, vocabulary as v},
};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{collections::BTreeSet, io, sync::Arc};

impl Pass {
    /// Passes inside each other. A shape can give itself, and then there is no end.
    const MOST_NESTED: usize = 64;

    /// Collect the values that do not conform to a shape that the expression gives for them.
    pub(super) async fn other_shapes(
        self: &Arc<Self>,
        query: &PlannedQuery,
        planned: &PlannedNodes,
        mut asked: ColumnCursor<QueriedRow, 5, Env>,
        answers: &mut Answers<'_>,
    ) -> io::Result<()> {
        let mut values: PairSession = self.env.sort_few();
        // The value, the focus node that has it, and how often.
        let mut owners: ColumnSession<[u64; 3], 3, Env> = self.env.sort_all();
        while let Some(rows) = asked.next().await? {
            // bounded: one block of rows, as the other one.
            let twice: Vec<_> = rows.iter().map(|[_, _, _, value, _]| [*value; 2]).collect();
            let by_value = rows.iter();
            let by_value = by_value.map(|[_, _, focus, value, times]| [*value, *focus, *times]);
            values.extend(&twice).await?;
            owners.extend(&by_value.collect::<Vec<_>>()).await?;
        }
        let values = values.finish().await?;
        if values.is_empty() {
            return Ok(());
        }
        let mut given: PairSession = self.env.sort_few();
        self.evaluate(query.shape, planned, &values, &mut given)
            .await?;
        let given = given.finish().await?;
        let failure = |failure| Cause::Expression {
            property: v::NODE_BY_EXPRESSION,
            part: v::NODE_BY_EXPRESSION,
            failure,
        };
        let mut wanted = self.env.sort_few();
        // bounded: by the shapes.
        let mut shapes = BTreeSet::new();
        let mut first = None;
        let mut rows = given.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows, times the shapes with one name.
            let mut waiting = Vec::with_capacity(rows.len());
            for [value, name] in rows {
                let id = Id::from_number(*name);
                let Some(places) = self.plan.names.get(&id) else {
                    if self.plan.deactivated.contains(&id) {
                        continue;
                    }
                    let cause = failure(EvaluationFailure::NoShape);
                    return Err(self.failure(query.shape, cause, *value).await);
                };
                first.get_or_insert(*value);
                for place in places {
                    shapes.insert((*place, *name));
                    waiting.push([ShapeUse::deciding(*place).number(), *value, 0]);
                }
            }
            wanted.extend(&waiting).await?;
        }
        let Some(first) = first else {
            return Ok(());
        };
        if self.depth == Self::MOST_NESTED {
            let cause = failure(EvaluationFailure::NestedTooDeeply);
            return Err(self.failure(query.shape, cause, first).await);
        }
        let decided = self
            .deciding(wanted.finish().await?, self.depth + 1)
            .await?;
        let mut failing: PairSession = self.env.sort_few();
        for (place, name) in shapes {
            let mut rows = decided.failing_of(&self.plan, ShapeUse::deciding(place));
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let rows: Vec<_> = rows.iter().map(|[_, node]| [*node, name]).collect();
                failing.extend(&rows).await?;
            }
        }
        let failing = failing.finish().await?;
        let (mut failing, mut given) = (failing.cursor(), given.cursor());
        let owners = owners.finish().await?;
        let mut owners = owners.cursor();
        // bounded: by the shapes.
        let mut names = Vec::new();
        while let Some(value) = failing.seek(&[0, 0]).await?.map(|rows| rows[0][0]) {
            names.clear();
            while let Some(row) = failing.seek(&[value, 0]).await?.map(|rows| rows[0])
                && row[0] == value
            {
                failing.consume(1);
                // The pass can also have come to a value and a shape that nobody asked for here.
                let next = given.seek(&row).await?;
                if next.is_some_and(|rows| rows[0] == row) {
                    names.push(row[1]);
                }
            }
            if names.is_empty() {
                continue;
            }
            while let Some(row) = owners.seek(&[value, 0, 0]).await?.map(|rows| rows[0])
                && row[0] == value
            {
                owners.consume(1);
                let [_, focus, times] = row;
                for name in &names {
                    let answer = Answer {
                        focus,
                        property: *name,
                        value,
                        message: 0,
                        times,
                    };
                    answers.add(answer, &[]).await?;
                }
            }
        }
        Ok(())
    }
}
