//! Writes the rows of a run to the output.
use super::{
    Env,
    axioms::Axioms,
    key::{Key, Order},
    tasks::Running,
    texts::{TextReader, Texts},
    writer::Writer,
};
use crate::cli::{
    id::Id,
    output::{Output, Record, Style, Term, Written},
};
use sort_governor::{ColumnRow, ColumnRun};
use std::{collections::VecDeque, io, ops::Bound, sync::Arc};

/// A row of a run that says in which graph its triple is, if the run has several.
pub(super) trait Statement: Copy {
    fn triple(&self) -> [Id; 3];
    fn graph(&self) -> Option<Id> {
        None
    }
}
impl Statement for Key {
    fn triple(&self) -> [Id; 3] {
        Key::triple(*self, Order::Pos)
    }
}
/// A triple of a named graph: the graph, the predicate, the object and the subject.
pub(super) type QuadRow = [u64; 4];
impl Statement for QuadRow {
    fn triple(&self) -> [Id; 3] {
        let [_, p, o, s] = self.map(Id::from_number);
        [s, p, o]
    }
    fn graph(&self) -> Option<Id> {
        Some(Id::from_number(self[0]))
    }
}

/// How rows are written.
#[derive(Clone)]
pub(super) struct Emission {
    pub env: Arc<Env>,
    pub texts: Arc<Texts>,
    pub style: Style,
    /// The graph of rows that do not name one.
    pub graph: Option<Id>,
    /// Rows to leave out, for a run of inferred ones.
    pub axioms: Option<Arc<Axioms>>,
}
/// What became of some rows.
#[derive(Default)]
pub(super) struct Emitted {
    bytes: Vec<u8>,
    pub written: Written,
    pub hidden: u64,
}

/// The text of the term that was asked for last.
struct Cached {
    reader: TextReader,
    id: Option<Id>,
    text: String,
}
impl Cached {
    fn new(texts: &Arc<Texts>) -> Self {
        Self {
            reader: TextReader::new(texts),
            id: None,
            text: String::new(),
        }
    }
    async fn term(&mut self, id: Id) -> io::Result<Term<'_>> {
        if self.id != Some(id) {
            self.id = None;
            self.text.clear();
            self.text.push_str(self.reader.get(id).await?);
            self.id = Some(id);
        }
        Ok(Term {
            class: id.class(),
            text: &self.text,
        })
    }
}

impl Emission {
    /// Rows that one task formats.
    const ROWS: u64 = 8 * 1024;

    /// Format on every worker and write in the order of the run.
    pub async fn write<R, const N: usize>(
        self,
        run: &ColumnRun<R, N, Env>,
        writer: &Writer,
    ) -> io::Result<Emitted>
    where
        R: ColumnRow<N> + Statement,
    {
        let most = 2 * self.env.budget.workers();
        let mut all = Emitted::default();
        // bounded: two parts for each worker. The tasks end with this future.
        let mut tasks = VecDeque::new();
        let mut parts = run.split(.., Self::ROWS).into_iter();
        loop {
            while tasks.len() < most
                && let Some(part) = parts.next()
            {
                let task = tokio::spawn(self.clone().format(run.clone(), part));
                tasks.push_back(Running(task));
            }
            let Some(task) = tasks.pop_front() else {
                return Ok(all);
            };
            let part = task.end().await?;
            writer.write(part.bytes).await?;
            all.written.add(part.written);
            all.hidden += part.hidden;
        }
    }
    async fn format<R, const N: usize>(
        self,
        run: ColumnRun<R, N, Env>,
        part: (Bound<R>, Bound<R>),
    ) -> io::Result<Emitted>
    where
        R: ColumnRow<N> + Statement,
    {
        let mut output = Output::new(self.style);
        let mut hidden = 0;
        let mut terms: [_; 4] = std::array::from_fn(|_| Cached::new(&self.texts));
        let wanted = self.axioms.is_none() || self.style.accepts(true);
        let mut rows = run.range(part);
        while let Some(rows) = rows.next().await? {
            if wanted {
                // bounded: the terms of one block.
                let ids: Vec<Id> = rows.iter().flat_map(Statement::triple).collect();
                let fetched = Arc::new(self.texts.fetch(&ids).await?);
                for cached in &mut terms {
                    cached.reader.expect(&fetched);
                }
            }
            for row in rows {
                let triple = row.triple();
                if self.axioms.as_ref().is_some_and(|a| a.hides(&triple)) {
                    hidden += 1;
                } else if wanted {
                    let graph = row.graph().or(self.graph);
                    Self::record(&mut output, &mut terms, triple, graph).await?;
                }
            }
        }
        Ok(Emitted {
            bytes: output.bytes,
            written: output.written,
            hidden,
        })
    }
    async fn record(
        output: &mut Output,
        [s, p, o, g]: &mut [Cached; 4],
        triple: [Id; 3],
        graph: Option<Id>,
    ) -> io::Result<()> {
        // Do not read texts that RDF has no place for.
        if !Record::is_rdf(&triple) {
            output.written.omitted += 1;
            return Ok(());
        }
        output.record(Record {
            subject: s.term(triple[0]).await?,
            predicate: p.term(triple[1]).await?,
            object: o.term(triple[2]).await?,
            graph: match graph {
                Some(name) => Some(g.term(name).await?),
                None => None,
            },
        })
    }
}
