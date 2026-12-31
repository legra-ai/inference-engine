//! Keeps the spellings of the input in an output that has one for each value, and gives reports
//! the same one.
use super::{
    super::{
        Env,
        derive::Bounds,
        findings::FindingRun,
        key::Key,
        run::{KeySession, Keys},
        service::Handle,
        tasks::Tasks,
    },
    Classes, Pairs,
    names::Shown,
    renames::Lookup,
};
use crate::engine::id::GraphId;
use std::{io, sync::Arc};

/// Literals that stand for all with their value in a graph, with the spelling that is written.
///
/// The one that stands for the others is the first that was read, so it depends on the order of
/// the input.
pub(in crate::engine::store) struct Spellings(Pairs);
impl Spellings {
    /// `None` if the graph has no value with several spellings.
    pub async fn of(handle: &Handle, classes: &Classes) -> io::Result<Option<Self>> {
        if classes.renames().is_none() {
            return Ok(None);
        }
        let Shown { spellings, .. } = Shown::names(handle, classes, false).await?;
        Ok((!spellings.is_empty()).then_some(Self(spellings)))
    }
    /// Give some terms the spelling that inferred facts have.
    pub async fn replace<'t>(&self, terms: impl Iterator<Item = &'t mut u64>) -> io::Result<()> {
        // bounded: the given terms.
        let terms: Vec<_> = terms.collect();
        let spelled = Lookup::table(&self.0, terms.iter().map(|term| **term).collect()).await?;
        for term in terms {
            *term = spelled.of(*term);
        }
        Ok(())
    }
}

impl Handle {
    /// Give the findings about a graph the spellings that its facts have.
    ///
    /// A finding about equal terms can be about two literals with one value. These keep their
    /// spellings, unless the graph does not have one.
    pub(in crate::engine::store) async fn respell_findings(
        &self,
        graph: GraphId,
        classes: &Classes,
    ) -> io::Result<()> {
        let env = &self.0.env;
        let mut findings = self.0.findings.lock().await;
        let found = std::mem::replace(&mut findings.of_graph, env.sort_few());
        let found: FindingRun = found.finish().await?;
        let spellings = match found.is_empty() {
            true => return Ok(()),
            false => Spellings::of(self, classes).await?,
        };
        let Some(spellings) = spellings else {
            findings.add(found);
            return Ok(());
        };
        let absent = classes.asked().absent();
        let mut respelled = env.sort_few();
        let mut rows = found.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut rows = rows.to_vec();
            let about = rows.iter_mut().filter(|row| row.is_about(graph));
            let terms = about.flat_map(|row| {
                let keeps = row.is_about_equal_terms();
                row.terms()
                    .filter(|term| !keeps || absent.contains(term))
                    .collect::<Vec<_>>()
            });
            spellings.replace(terms).await?;
            respelled.extend(&rows).await?;
        }
        findings.add(respelled.finish().await?);
        Ok(())
    }
}

/// Rows of the input with a literal that has the same value as another one.
pub(super) struct Respelled {
    /// These rows with the spelling that an inferred fact has. They repeat the input.
    pub repeated: Keys,
    /// These rows as they are written, if the output shows them with other names: each
    /// has the spelling of the input.
    pub kept: Keys,
}
/// Reads some rows of the input.
struct Reading {
    shown: Arc<Shown>,
    /// What `owl:sameAs` is called, if the rows get the names of the output.
    compact: Option<u64>,
    repeated: KeySession,
    kept: KeySession,
}
impl Respelled {
    /// Rows that one task reads.
    const PART: u64 = 256 * 1024;

    /// `compact` is what `owl:sameAs` is called in an output that shows the input with
    /// one name of each class.
    pub async fn new(
        env: &Arc<Env>,
        shown: &Arc<Shown>,
        asserted: &[Keys],
        compact: Option<u64>,
    ) -> io::Result<Self> {
        let sort = || KeySession::with_storage(env.budget.plan(), env.clone()).distinct();
        let (mut repeated, mut kept) = (sort(), sort());
        if !shown.spellings.is_empty() {
            let empty = [repeated.fork(), kept.fork()];
            let parts = asserted.iter().flat_map(|keys| {
                let parts = keys.split(.., Self::PART).into_iter();
                parts.map(move |part| (keys.clone(), part))
            });
            let mut tasks = Tasks::new(env.budget.workers(), parts, |(keys, part)| {
                let reading = Reading {
                    shown: shown.clone(),
                    compact,
                    repeated: empty[0].fork(),
                    kept: empty[1].fork(),
                };
                reading.read(keys, part)
            });
            while let Some(part) = tasks.next().await? {
                repeated.join(part.repeated).await?;
                kept.join(part.kept).await?;
            }
        }
        let workers = env.budget.workers();
        Ok(Self {
            repeated: repeated.with_workers(workers).finish().await?,
            kept: kept.with_workers(workers).finish().await?,
        })
    }
}
impl Reading {
    async fn read(mut self, keys: Keys, part: Bounds) -> io::Result<Self> {
        let mut rows = keys.range(part);
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows, sorted by their object.
            let mut found: Vec<[u64; 3]> = rows.iter().map(|key| key.fields()).collect();
            found.sort_unstable_by_key(|[_, object, _]| *object);
            let spelled = Self::spelled(&self.shown.spellings, found).await?;
            // bounded: one block of rows.
            let (mut repeated, mut kept) = (Vec::new(), Vec::new());
            match self.compact {
                None => repeated.extend(spelled.iter().map(|([p, _, s], to)| [*p, *to, *s])),
                Some(same_as) => {
                    let terms = spelled.iter().flat_map(|(row, _)| *row).collect();
                    let names = Lookup::table(&self.shown.renamed, terms).await?;
                    for ([p, o, s], to) in spelled {
                        let [p, s] = [p, s].map(|term| names.of(term));
                        // No name equals such a literal. A statement that one does is
                        // wrong, and is written as it is.
                        if p != same_as {
                            repeated.push([p, to, s]);
                            kept.push([p, o, s]);
                        }
                    }
                }
            }
            for (session, rows) in [(&mut self.repeated, repeated), (&mut self.kept, kept)] {
                // bounded: one block of rows.
                let rows: Vec<_> = rows.into_iter().map(Key::pack).collect();
                session.extend(&rows).await?;
            }
        }
        self.repeated.flush().await?;
        self.kept.flush().await?;
        Ok(self)
    }
    /// The rows whose object has several spellings, with the one to write. The rows are
    /// sorted by their object.
    async fn spelled(spellings: &Pairs, rows: Vec<[u64; 3]>) -> io::Result<Vec<([u64; 3], u64)>> {
        // bounded: one block of rows.
        let mut found = Vec::new();
        let mut known = spellings.cursor();
        for row in rows {
            let Some(rest) = known.seek(&[row[1], 0]).await? else {
                break;
            };
            let [literal, to] = rest[0];
            found.extend((literal == row[1]).then_some((row, to)));
        }
        Ok(found)
    }
}
