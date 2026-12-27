//! The constraints about the nodes that say something about statements.
use super::{
    Check, Output,
    output::{Applied, Asked, Found, Rows},
    pass::{Pass, Range},
    paths::Joined,
    plan::Plan,
    shape_use::ShapeUse,
};
use crate::engine::{
    id::{Id, TermClass},
    store::{
        Env,
        equality::Classes,
        key::{KeyRange, Order},
        lexicon::Lexicon,
        run::Run,
        tasks::Tasks,
    },
};
use std::{io, sync::Arc};

/// A property, the subject and the object of a statement with it, and a node about that.
type ReifierRow = [u64; 4];

/// The reifiers of all statements with the properties that shapes ask for.
#[derive(Clone)]
pub(super) struct Reifiers(Rows<4>);
impl Reifiers {
    pub async fn find(
        env: &Arc<Env>,
        lexicon: &Lexicon,
        runs: &[Arc<Run>],
        plan: &Plan,
        classes: Option<&Classes>,
    ) -> io::Result<Self> {
        let mut found = env.sort_few();
        let wanted = plan.reified_properties();
        let Some(reifies) = plan.reifies.filter(|_| !wanted.is_empty()) else {
            return Ok(Self(found.finish().await?));
        };
        let reifies = reifies.number();
        let mut terms = env.sort_few();
        for run in runs {
            let mut rows = run.keys.range(KeyRange::prefix(&[reifies]));
            while let Some(rows) = rows.next().await? {
                let objects = rows.iter().map(|key| key.fields()[1]);
                let is_triple = |term: &u64| Id::from_number(*term).class() == TermClass::Triple;
                // bounded: one block of rows.
                let mut objects: Vec<_> = objects.filter(is_triple).map(|term| [term]).collect();
                objects.dedup();
                terms.extend(&objects).await?;
            }
        }
        let mut joined = Joined::open(env, runs, Order::Pos, reifies).await?;
        let mut terms = terms.finish().await?.cursor();
        // bounded: one block of rows, as is the other one.
        let (mut read, mut rows) = (Vec::new(), Vec::<ReifierRow>::new());
        while let Some(group) = lexicon.next_group(&mut terms).await? {
            let components = lexicon.known_components_of(&group).await?;
            for (term, components) in group.iter().zip(components) {
                // Without one of its terms, the statement is not there.
                let Some(components) = components else {
                    continue;
                };
                let mut components = components.map(Id::number);
                if let Some(classes) = classes {
                    classes.rename_all(&mut components).await?;
                }
                let [subject, predicate, object] = components;
                if !wanted.contains(&predicate) {
                    continue;
                }
                joined.find(term.number());
                while joined.next(&mut read).await? {
                    let reifiers = read.iter();
                    rows.extend(reifiers.map(|node| [predicate, subject, object, *node]));
                    if rows.len() >= Output::TOGETHER {
                        found.extend(&rows).await?;
                        rows.clear();
                    }
                }
            }
        }
        found.extend(&rows).await?;
        Ok(Self(found.finish().await?))
    }
}
impl Pass {
    /// Look for the reifiers that the shapes of one layer ask for. They can be focus nodes of
    /// later layers.
    pub async fn read_reifiers(self: &Arc<Self>) -> io::Result<()> {
        let values = Output::take(&self.output.reified).await?;
        let parts = Self::parts(&values, 3).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone().read_some_reifiers(values.clone(), range)
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn read_some_reifiers(
        self: Arc<Self>,
        values: Rows<6>,
        range: Range<6>,
    ) -> io::Result<()> {
        let mut found = self.found();
        let mut reifiers = self.reifiers.0.cursor();
        let mut last = None;
        let mut rows = values.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[..3] == b[..3]) {
                let [property, subject, object, ..] = rows[0];
                let statement = [property, subject, object];
                // The rows of a statement can go on in the next block.
                if last.replace(statement) == Some(statement) {
                    reifiers = self.reifiers.0.cursor();
                }
                let first = [property, subject, object, 0];
                let mut is_reified = false;
                while let Some(known) = reifiers.seek(&first).await? {
                    let count = known.partition_point(|row| row[..3] == statement);
                    if count == 0 {
                        break;
                    }
                    is_reified = true;
                    for [.., reifier] in &known[..count] {
                        self.reified(rows, Some(*reifier), &mut found);
                    }
                    reifiers.consume(count);
                    found.hand_over(&self.output).await?;
                }
                if !is_reified {
                    self.reified(rows, None, &mut found);
                    found.hand_over(&self.output).await?;
                }
            }
        }
        found.finish(&self.output).await
    }
    /// A reifier of the statement that some rows are about, or none.
    fn reified(&self, rows: &[[u64; 6]], reifier: Option<u64>, found: &mut Found<'_>) {
        for [_, focus, value, shape, place, times] in rows {
            let asked = Asked {
                shape: ShapeUse::from_number(*shape),
                place: *place,
                node: Applied {
                    focus: *focus,
                    times: *times,
                },
            };
            let check = &self.plan.shape(asked.shape).checks[*place as usize];
            let Check::Reifiers {
                shape, required, ..
            } = check
            else {
                continue;
            };
            match (reifier, shape) {
                (None, _) if *required => found.violated(asked, *value),
                (Some(reifier), Some(shape)) => found.ask(*shape, asked, *value, reifier),
                // Every node conforms to a deactivated shape.
                _ => {}
            }
        }
    }
}
