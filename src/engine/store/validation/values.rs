//! The checks that are made for all values of a graph together.
use super::{
    Check,
    instances::Instances,
    output::{Applied, Found, TestRow},
    pass::Pass,
};
use crate::engine::{
    id::Id,
    rdf::TermSyntax,
    store::{Env, tasks::Tasks, texts::TextReader, texts::Texts},
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, ops::Bound, sync::Arc};
use tokio::sync::Mutex;

impl Pass {
    /// Rows that are worth a task of their own.
    const TESTS: u64 = 64 * 1024;

    pub async fn take<const N: usize>(
        session: &Mutex<ColumnSession<[u64; N], N, Env>>,
    ) -> io::Result<ColumnRun<[u64; N], N, Env>>
    where
        [u64; N]: sort_governor::ColumnRow<N>,
    {
        let mut session = session.lock().await;
        let empty = session.fork();
        Ok(std::mem::replace(&mut *session, empty).finish().await?)
    }
    /// Read the text of each value that needs it once, and decide its tests.
    pub async fn test_values(self: &Arc<Self>, texts: &Arc<Texts>) -> io::Result<()> {
        let tests = Self::take(&self.output.tests).await?;
        let parts = tests.split(.., Self::TESTS).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone().test_part(tests.clone(), range, texts.clone())
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn test_part(
        self: Arc<Self>,
        tests: ColumnRun<TestRow, 5, Env>,
        range: (Bound<TestRow>, Bound<TestRow>),
        texts: Arc<Texts>,
    ) -> io::Result<()> {
        let mut found = Found::new(self.graph);
        let mut reader = TextReader::new(&texts);
        let syntax = TermSyntax::new();
        // bounded: the longest term.
        let mut text = Vec::new();
        let mut rows = tests.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunks(self.env.budget.texts()) {
                let same_value = || rows.chunk_by(|a, b| a[0] == b[0]);
                let values = same_value().map(|rows| Id::from_number(rows[0][0]));
                reader.fetch(values).await?;
                for rows in same_value() {
                    text.clear();
                    let value = rows[0][0];
                    text.extend_from_slice(reader.get(Id::from_number(value)).await?.as_bytes());
                    let term = syntax.term(&mut text)?;
                    for rows in rows.chunk_by(|a, b| a[..3] == b[..3]) {
                        let [_, shape, place, ..] = rows[0];
                        let checks = &self.plan.shapes[shape as usize].checks;
                        let Check::Value(test) = &checks[place as usize] else {
                            continue;
                        };
                        if !test.accepts(&term) {
                            for [.., focus, times] in rows {
                                let node = Applied {
                                    focus: *focus,
                                    times: *times,
                                };
                                found.result([shape, place], node, value);
                            }
                        }
                    }
                }
                found.hand_over(&self.output).await?;
            }
        }
        found.finish(&self.output).await
    }
    /// Find the values that are no instances of the classes that they should have.
    pub async fn test_classes(&self, instances: &Instances) -> io::Result<()> {
        let mut found = Found::new(self.graph);
        let mut instances = instances.0.cursor();
        let mut last = None;
        let mut rows = Self::take(&self.output.classes).await?.cursor();
        while let Some(rows) = rows.next().await? {
            for [set, value, shape, place, focus, times] in rows {
                let wanted = [*set, *value];
                let is_instance = match last {
                    Some((known, is_instance)) if known == wanted => is_instance,
                    _ => {
                        let next = instances.seek(&wanted).await?;
                        next.is_some_and(|rows| rows[0] == wanted)
                    }
                };
                last = Some((wanted, is_instance));
                if !is_instance {
                    let node = Applied {
                        focus: *focus,
                        times: *times,
                    };
                    found.result([*shape, *place], node, *value);
                }
            }
            found.hand_over(&self.output).await?;
        }
        found.finish(&self.output).await
    }
}
