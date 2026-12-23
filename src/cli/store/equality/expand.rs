//! Writes the facts of every member of each class.
use super::{
    super::{
        Env,
        derive::Bounds,
        emit::{Emission, Emitted, Formatter},
        key::{Key, KeyRange},
        relation::View,
        run::Keys,
        service::Handle,
        tasks::Tasks,
        writer::Writer,
    },
    Classes,
    groups::Groups,
    names::Shown,
    respell::Respelled,
};
use crate::cli::id::{GraphId, Id, TermClass};
use sort_governor::ColumnDifference;
use std::{io, sync::Arc};

const SAME_AS: &str = "http://www.w3.org/2002/07/owl#sameAs";

/// The rows of a graph over representatives, on their way to the output.
#[derive(Clone)]
pub(in crate::cli::store) struct Expansion {
    handle: Handle,
    emission: Emission,
    writer: Writer,
    /// The terms to write for each representative.
    shown: Arc<Shown>,
    /// `owl:sameAs` as the output has it, if that shows one term of each class.
    linked: Option<u64>,
    /// How the rows of the input are written, if they were not yet.
    stated: Option<Emission>,
    /// Rows of the input that differ from what is written only in a spelling.
    respelled: Arc<Respelled>,
    /// Rows that were written before.
    // bounded: some for each power of four of the rows.
    asserted: Arc<[Keys]>,
}
impl Expansion {
    /// Rows that one task reads.
    const PART: u64 = 64 * 1024;

    pub async fn new(handle: Handle, graph: GraphId, classes: &Classes) -> io::Result<Self> {
        let shared = &handle.0;
        let (emission, writer) = shared.inferred(graph.name());
        let writer = writer.clone();
        let mut linked = None;
        let shown = if shared.expands() {
            Shown::all(&handle, classes).await?
        } else {
            let shown = Shown::names(&handle, classes, shared.compacts()).await?;
            let same_as = handle.resolve_iri(SAME_AS).await?;
            let same_as = classes.representative(same_as).await?.number();
            linked = Some(shown.name(same_as).await?);
            shown
        };
        let shown = Arc::new(shown);
        let same_as = linked.filter(|_| shared.compacts());
        let respelled = Respelled::new(&shared.env, &shown, &classes.asserted, same_as).await?;
        Ok(Self {
            respelled: Arc::new(respelled),
            stated: shared.stated(graph.name()),
            emission,
            writer,
            shown,
            linked,
            asserted: classes.asserted.clone(),
            handle,
        })
    }
    fn env(&self) -> &Arc<Env> {
        &self.handle.0.env
    }
    /// Rows that one task expands and sorts together.
    fn batch(&self) -> usize {
        self.env().budget.sorted_rows() / 8
    }
    /// Write every inferred row, on every worker and in any order. A row is counted
    /// before it is written, so the limit of inferred rows ends the run with a part of
    /// them in the output.
    pub async fn write(self, view: &View, classes: &Classes) -> io::Result<()> {
        let workers = self.env().budget.workers();
        let parts = view.runs().into_iter().flat_map(|run| {
            let parts = run.keys.split(.., Self::PART).into_iter();
            parts.map(move |part| (run.keys.clone(), part))
        });
        let read = |(keys, part)| self.clone().part(keys, part);
        let mut tasks = Tasks::new(workers, parts, read);
        while let Some(emitted) = tasks.next().await? {
            self.emitted(emitted);
        }
        if let Some(same_as) = self.linked {
            self.links(same_as).await?;
        }
        self.kept().await?;
        if self.stated.is_some() && classes.contradicted {
            self.contradictions(classes).await?;
        }
        Ok(())
    }
    /// Write the rows of the input that keep their spelling under other names.
    async fn kept(&self) -> io::Result<()> {
        let kept = &self.respelled.kept;
        let read = |part| {
            let this = self.clone();
            async move {
                let mut sink = Sink {
                    keeps: true,
                    ..this.sink()
                };
                let mut rows = this.respelled.kept.range(part);
                while let Some(rows) = rows.next().await? {
                    sink.extend(rows).await?;
                }
                sink.finish().await
            }
        };
        let parts = kept.split(.., Self::PART).into_iter();
        let mut tasks = Tasks::new(self.env().budget.workers(), parts, read);
        while let Some(emitted) = tasks.next().await? {
            self.emitted(emitted);
        }
        Ok(())
    }
    fn emitted(&self, all: Vec<Emitted>) {
        for emitted in &all {
            self.handle.0.emitted(emitted);
        }
    }
    fn sink(&self) -> Sink<'_> {
        let formatter = |emission: &Emission| emission.clone().formatter(self.writer.clone());
        Sink {
            limit: self.batch(),
            rows: Vec::new(),
            formatter: formatter(&self.emission),
            stated: self.stated.as_ref().map(formatter),
            keeps: false,
            expansion: self,
        }
    }
    async fn part(self, keys: Keys, part: Bounds) -> io::Result<Vec<Emitted>> {
        let mut sink = self.sink();
        let members = &self.shown.members;
        let mut rows = keys.range(part);
        while let Some(found) = rows.fill().await? {
            let count = found.len().min(self.batch());
            if members.is_empty() {
                sink.extend(&found[..count]).await?;
            } else {
                let groups = Groups::load(members, &found[..count], self.batch()).await?;
                for key in &found[..count] {
                    groups.expand(*key, &mut sink).await?;
                }
            }
            rows.consume(count);
        }
        sink.finish().await
    }
    /// Write which terms are equal to the one that the output has.
    async fn links(&self, same_as: u64) -> io::Result<()> {
        let mut sink = self.sink();
        let mut rows = self.shown.links.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[name, term]| {
                // A literal has no place but as an object.
                let class = Id::from_number(*term).class();
                if class.is_literal() || class == TermClass::Triple {
                    Key::pack([same_as, *term, *name])
                } else {
                    Key::pack([same_as, *name, *term])
                }
            });
            // bounded: one block of rows.
            sink.extend(&rows.collect::<Vec<_>>()).await?;
        }
        self.emitted(sink.finish().await?);
        Ok(())
    }
    /// Write the equalities of the input that no rule has read, because they cannot be.
    async fn contradictions(&self, classes: &Classes) -> io::Result<()> {
        let mut sink = Sink {
            keeps: true,
            ..self.sink()
        };
        let same_as = self.handle.resolve_iri(SAME_AS).await?;
        let same_as = classes.representative(same_as).await?.number();
        self.unequal(classes, same_as, &mut sink).await?;
        // What else `owl:sameAs` is called.
        let members = classes.members(self.env()).await?;
        let mut names = members.range([same_as, 0]..=[same_as, u64::MAX]);
        while let Some(names) = names.next().await? {
            for [_, name] in names.iter().filter(|[_, name]| *name != same_as) {
                self.unequal(classes, *name, &mut sink).await?;
            }
        }
        self.emitted(sink.finish().await?);
        Ok(())
    }
    /// The rows of the input with one predicate, whose terms are not in one class.
    async fn unequal(&self, classes: &Classes, name: u64, sink: &mut Sink<'_>) -> io::Result<()> {
        for run in self.asserted.iter() {
            let mut rows = run.range(KeyRange::prefix(&[name]));
            while let Some(rows) = rows.next().await? {
                let ends = rows
                    .iter()
                    .map(|key| key.fields())
                    .flat_map(|[_, o, s]| [o, s]);
                let names = classes.representatives(ends.collect()).await?;
                let unequal = rows.iter().filter(|key| {
                    let [_, o, s] = key.fields();
                    names.of(o) != names.of(s)
                });
                // bounded: one block of rows.
                let unequal: Vec<_> = unequal.copied().collect();
                sink.extend(&unequal).await?;
            }
        }
        Ok(())
    }
}

/// Collects rows, and writes those that are not written yet.
pub(super) struct Sink<'a> {
    expansion: &'a Expansion,
    formatter: Formatter,
    /// For rows of the input, if these were not written when they were read.
    stated: Option<Formatter>,
    // bounded: `limit` rows.
    rows: Vec<Key>,
    limit: usize,
    /// Whether the rows have the spellings of the input.
    keeps: bool,
}
impl Sink<'_> {
    pub async fn extend(&mut self, mut rows: &[Key]) -> io::Result<()> {
        while !rows.is_empty() {
            let count = rows.len().min(self.limit - self.rows.len());
            self.rows.extend_from_slice(&rows[..count]);
            rows = &rows[count..];
            if self.rows.len() == self.limit {
                self.flush().await?;
            }
        }
        Ok(())
    }
    async fn flush(&mut self) -> io::Result<()> {
        self.rows.sort_unstable();
        let repeated = &self.expansion.respelled.repeated;
        if !self.keeps
            && !repeated.is_empty()
            && let (Some(first), Some(last)) = (self.rows.first(), self.rows.last())
        {
            let range = KeyRange {
                first: *first,
                last: *last,
            };
            let mut known = ColumnDifference::new(std::slice::from_ref(repeated), range);
            known.retain_others(&mut self.rows).await?;
        }
        let (Some(first), Some(last)) = (self.rows.first(), self.rows.last()) else {
            return Ok(());
        };
        let (first, last) = (*first, *last);
        let range = KeyRange { first, last };
        let mut known = ColumnDifference::new(&self.expansion.asserted, range);
        let Some(stated) = &mut self.stated else {
            known.retain_others(&mut self.rows).await?;
            return self.inferred().await;
        };
        // bounded: `limit` rows.
        let mut inferred = self.rows.clone();
        known.retain_others(&mut inferred).await?;
        let mut others = inferred.iter().peekable();
        self.rows.retain(|row| others.next_if_eq(&row).is_none());
        stated.rows(&self.rows).await?;
        self.rows = inferred;
        self.inferred().await
    }
    /// Write what is left, which is not in the input.
    async fn inferred(&mut self) -> io::Result<()> {
        if let Some(same_as) = self.expansion.linked {
            // Every term equals itself.
            self.rows.retain(|row| {
                let [p, o, s] = row.fields();
                p != same_as || o != s
            });
        }
        let shared = &self.expansion.handle.0;
        shared.count_inferred(self.rows.len() as u64, 0)?;
        self.formatter.rows(&self.rows).await?;
        self.rows.clear();
        Ok(())
    }
    async fn finish(mut self) -> io::Result<Vec<Emitted>> {
        self.flush().await?;
        let mut all = vec![self.formatter.finish().await?];
        if let Some(stated) = self.stated {
            all.push(stated.finish().await?);
        }
        Ok(all)
    }
}
