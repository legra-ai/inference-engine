//! Constraints whose expression gives the shapes that a value has to conform to.
//!
//! Which shapes these are is only known now. One pass decides about the values of all these
//! constraints together.
use super::{
    answers::{Answer, Answers},
    expressions::PlannedNodes,
    failure::Cause,
    known::Decision,
    output::Rows,
    pass::Pass,
    prepared::Prepared,
    queries::Question,
    shape_use::ShapeUse,
};
use crate::{
    engine::{
        id::Id,
        store::{Env, paths::PairSession, tasks::Tasks},
    },
    shacl::{EvaluationFailure, PartName, vocabulary as v},
};
use sort_governor::ColumnSession;
use std::{collections::BTreeSet, io, sync::Arc};

/// The shapes that the expression of a constraint gives.
struct Given {
    question: Question,
    /// The value, the focus node that has it, and how often.
    owners: Rows<3>,
    /// The value and the name of a shape.
    names: Rows<2>,
    /// The places of the shapes, with their names.
    // bounded: by the shapes.
    shapes: BTreeSet<(usize, u64)>,
    /// What the shapes have to decide.
    wanted: Rows<3>,
    /// One of the values.
    first: u64,
}
impl Pass {
    /// Passes inside each other. A shape can give itself, and then there is no end.
    const MOST_NESTED: usize = 64;

    pub(super) async fn answer_about_shapes(
        self: &Arc<Self>,
        // bounded: by the constraints of the shapes.
        questions: Vec<Question>,
    ) -> io::Result<()> {
        let workers = self.env.budget.workers();
        let questions = questions.into_iter();
        let mut tasks = Tasks::new(workers, questions, |question| self.clone().given(question));
        // bounded: by the constraints of the shapes.
        let mut all = Vec::new();
        while let Some(given) = tasks.next().await? {
            all.extend(given);
        }
        drop(tasks);
        let first = all
            .iter()
            .min_by_key(|one: &&Given| (one.question.query, one.question.shape.number()));
        let Some(first) = first else {
            return Ok(());
        };
        if self.depth == Self::MOST_NESTED {
            let shape = self.plan.queries[first.question.query].shape;
            let cause = Self::cause(EvaluationFailure::NestedTooDeeply);
            return Err(self.failure(shape, cause, first.first).await);
        }
        let mut wanted: ColumnSession<[u64; 3], 3, Env> = self.env.sort_few();
        for one in &all {
            wanted.push_run(one.wanted.clone());
        }
        let wanted = wanted.finish().await?;
        let decided = Arc::new(self.decided_about(wanted, self.depth + 1).await?);
        let mut tasks = Tasks::new(workers, all.into_iter(), |given| {
            self.clone().answer_shapes(given, decided.clone())
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    const fn cause(failure: EvaluationFailure) -> Cause {
        Cause::Expression {
            property: v::NODE_BY_EXPRESSION,
            part: PartName::Known(v::NODE_BY_EXPRESSION),
            failure,
        }
    }
    fn nodes_of(&self, question: &Question) -> io::Result<&PlannedNodes> {
        match &self.plan.queries[question.query].prepared {
            Prepared::NodeShapes(nodes) => Ok(nodes),
            _ => Err(io::Error::other("the constraint gives no shapes")),
        }
    }
    /// Run the expression. `None` if it gives nothing to decide.
    async fn given(self: Arc<Self>, question: Question) -> io::Result<Option<Given>> {
        let query = &self.plan.queries[question.query];
        let mut values: PairSession = self.env.sort_few();
        let mut owners: ColumnSession<[u64; 3], 3, Env> = self.env.sort_all();
        let mut asked = question.cursor(query);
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
            return Ok(None);
        }
        let mut names: PairSession = self.env.sort_few();
        self.evaluate(query.shape, self.nodes_of(&question)?, &values, &mut names)
            .await?;
        let names = names.finish().await?;
        let mut wanted = self.env.sort_few();
        let mut shapes = BTreeSet::new();
        let mut first = None;
        let mut rows = names.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows, times the shapes with one name.
            let mut waiting = Vec::with_capacity(rows.len());
            for [value, name] in rows {
                let id = Id::from_number(*name);
                let Some(places) = self.plan.names.get(&id) else {
                    if self.plan.deactivated.contains(&id) {
                        continue;
                    }
                    let cause = Cause::GivesNoShape(*name);
                    return Err(self.failure(query.shape, cause, *value).await);
                };
                first.get_or_insert(*value);
                for place in places {
                    if self.plan.unusable.unsupported.contains(place) {
                        return Err(self.failure(*place, Cause::Unsupported, *value).await);
                    }
                    shapes.insert((*place, *name));
                    waiting.push([ShapeUse::deciding(*place).number(), *value, 0]);
                }
            }
            wanted.extend(&waiting).await?;
        }
        let Some(first) = first else {
            return Ok(None);
        };
        Ok(Some(Given {
            question,
            owners: owners.finish().await?,
            names,
            shapes,
            wanted: wanted.finish().await?,
            first,
        }))
    }
    /// Report the values that do not conform to a shape that the expression gives for them.
    async fn answer_shapes(
        self: Arc<Self>,
        given: Given,
        decided: Arc<Vec<Arc<Decision>>>,
    ) -> io::Result<()> {
        let query = &self.plan.queries[given.question.query];
        let statements = self.statements.as_ref();
        let statements = statements.ok_or_else(|| io::Error::other("no query was expected"))?;
        let mut answers = Answers::new(&self, statements, query);
        let mut failing: PairSession = self.env.sort_few();
        for (place, name) in &given.shapes {
            for decision in decided.iter() {
                let mut rows = decision.failing_of(&self.plan, ShapeUse::deciding(*place));
                while let Some(rows) = rows.next().await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = rows.iter().map(|[_, node]| [*node, *name]).collect();
                    failing.extend(&rows).await?;
                }
            }
        }
        let failing = failing.finish().await?;
        let (mut failing, mut wanted) = (failing.cursor(), given.names.cursor());
        let mut owners = given.owners.cursor();
        // bounded: by the shapes.
        let mut names = Vec::new();
        while let Some(value) = failing.seek(&[0, 0]).await?.map(|rows| rows[0][0]) {
            names.clear();
            while let Some(row) = failing.seek(&[value, 0]).await?.map(|rows| rows[0])
                && row[0] == value
            {
                failing.consume(1);
                // Others can have asked the shape about values that this constraint does not have.
                let next = wanted.seek(&row).await?;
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
        let found = answers.finish().await?;
        self.report_answers(query, given.question.shape, &found)
            .await
    }
}
