//! Writes the rows of a run to the output.
use super::{
    Env,
    axioms::Axioms,
    key::{Key, Order},
    tasks::Tasks,
    texts::{TextReader, Texts},
    writer::Writer,
};
use crate::cli::{
    id::Id,
    output::{Output, Record, Style, Term, Written},
};
use sort_governor::{ColumnRow, ColumnRun};
use std::{io, ops::Bound, sync::Arc};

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
    /// Formatted bytes that a task collects before it writes them.
    const BYTES: usize = 256 * 1024;
    /// What the encoded chunks with the terms of a row take on disk, about.
    const ROW_BYTES: usize = 2 * 1024;

    /// Format and write on every worker, in any order.
    pub async fn write<R, const N: usize>(
        self,
        run: &ColumnRun<R, N, Env>,
        writer: &Writer,
    ) -> io::Result<Emitted>
    where
        R: ColumnRow<N> + Statement,
    {
        let workers = self.env.budget.workers();
        let mut all = Emitted::default();
        let parts = run.split(.., Self::ROWS).into_iter();
        let mut tasks = Tasks::new(workers, parts, |part| {
            self.clone().format(run.clone(), part, writer.clone())
        });
        while let Some(part) = tasks.next().await? {
            all.written.add(part.written);
            all.hidden += part.hidden;
        }
        Ok(all)
    }
    async fn format<R, const N: usize>(
        self,
        run: ColumnRun<R, N, Env>,
        part: (Bound<R>, Bound<R>),
        writer: Writer,
    ) -> io::Result<Emitted>
    where
        R: ColumnRow<N> + Statement,
    {
        let mut formatter = self.formatter(writer);
        let mut rows = run.range(part);
        while let Some(rows) = rows.next().await? {
            formatter.rows(rows).await?;
        }
        formatter.finish().await
    }
    /// Write rows from one task.
    pub fn formatter(self, writer: Writer) -> Formatter {
        Formatter {
            output: Output::new(self.style),
            hidden: 0,
            terms: std::array::from_fn(|_| Cached::new(&self.texts)),
            writer,
            emission: self,
        }
    }
}
/// Formats rows, and writes many of them together.
pub(super) struct Formatter {
    emission: Emission,
    output: Output,
    hidden: u64,
    terms: [Cached; 4],
    writer: Writer,
}
impl Formatter {
    pub async fn rows<R: Statement>(&mut self, rows: &[R]) -> io::Result<()> {
        let axioms = self.emission.axioms.clone();
        let wanted = axioms.is_none() || self.emission.style.accepts(true);
        let together = self.emission.env.budget.text_bytes() / Emission::ROW_BYTES;
        for rows in rows.chunks(together) {
            if wanted {
                self.expect(rows).await?;
            }
            for row in rows {
                let triple = row.triple();
                if axioms.as_ref().is_some_and(|a| a.hides(&triple)) {
                    self.hidden += 1;
                } else if wanted {
                    let graph = row.graph().or(self.emission.graph);
                    self.record(triple, graph).await?;
                }
                if self.output.bytes.len() >= Emission::BYTES {
                    let bytes = std::mem::take(&mut self.output.bytes);
                    self.writer.write(bytes).await?;
                }
            }
        }
        Ok(())
    }
    pub async fn finish(self) -> io::Result<Emitted> {
        self.writer.write(self.output.bytes).await?;
        Ok(Emitted {
            written: self.output.written,
            hidden: self.hidden,
        })
    }
    /// Read the texts of some rows together.
    async fn expect<S: Statement>(&mut self, rows: &[S]) -> io::Result<()> {
        // The texts of the rows before make room first.
        for cached in &mut self.terms {
            cached.reader.expect(&Arc::default());
        }
        // bounded: the terms of `Budget::text_bytes` / `ROW_BYTES` rows.
        let ids: Vec<Id> = rows.iter().flat_map(Statement::triple).collect();
        let fetched = Arc::new(self.emission.texts.fetch(&ids).await?);
        for cached in &mut self.terms {
            cached.reader.expect(&fetched);
        }
        Ok(())
    }
    async fn record(&mut self, triple: [Id; 3], graph: Option<Id>) -> io::Result<()> {
        let output = &mut self.output;
        let [s, p, o, g] = &mut self.terms;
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
