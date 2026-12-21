//! Writes the rows of a run to the output.
use super::{
    Env,
    axioms::Axioms,
    key::{KeyRange, Order},
    run::{Run, RunCursor},
    texts::{TextReader, Texts},
    writer::Writer,
};
use crate::cli::{
    id::{GraphId, Id},
    output::{Output, Record, Style, Term, Written},
};
use std::{collections::VecDeque, io, ops::Range, sync::Arc};

/// Blocks that one task formats.
const BLOCKS: usize = 2;

pub(super) struct Emission {
    pub env: Arc<Env>,
    pub texts: Arc<Texts>,
    pub style: Style,
    pub graph: GraphId,
    pub run: Arc<Run>,
    /// Rows to leave out, for a run of inferred ones.
    pub axioms: Option<Arc<Axioms>>,
}
type Formatted = (Vec<u8>, Written, u64);

/// The text of the term that was asked for last.
struct Cached {
    reader: TextReader,
    id: Option<Id>,
    text: String,
}
impl Cached {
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
    /// Format on every worker and write in key order. Returns what was written and
    /// how many rows were left out.
    pub async fn write(self, writer: &Writer) -> io::Result<(Written, u64)> {
        let this = Arc::new(self);
        let blocks = this.run.blocks().len();
        let most = 2 * this.env.budget.workers();
        let mut written = Written::default();
        let mut hidden = 0;
        // bounded: two parts for each worker.
        let mut tasks = VecDeque::new();
        let mut starts = (0..blocks).step_by(BLOCKS);
        loop {
            while tasks.len() < most
                && let Some(start) = starts.next()
            {
                let part = start..blocks.min(start + BLOCKS);
                tasks.push_back(tokio::spawn(this.clone().format(part)));
            }
            let Some(task) = tasks.pop_front() else {
                return Ok((written, hidden));
            };
            let (bytes, part, left_out) = task.await.map_err(io::Error::other)??;
            writer.write(bytes).await?;
            written.add(part);
            hidden += left_out;
        }
    }
    async fn format(self: Arc<Self>, blocks: Range<usize>) -> io::Result<Formatted> {
        let mut output = Output::new(self.style);
        let mut hidden = 0;
        let cached = || Cached {
            reader: TextReader::new(&self.texts),
            id: None,
            text: String::new(),
        };
        let mut terms = [cached(), cached(), cached(), cached()];
        let wanted = self.axioms.is_none() || self.style.accepts(true);
        let mut rows = RunCursor::over(self.run.clone(), KeyRange::ALL, blocks);
        while let Some(keys) = rows.next().await? {
            if wanted {
                // bounded: the terms of one block.
                let ids: Vec<Id> = keys.iter().flat_map(|k| k.triple(Order::Pos)).collect();
                let fetched = Arc::new(self.texts.fetch(&ids).await?);
                for cached in &mut terms {
                    cached.reader.expect(&fetched);
                }
            }
            for key in keys {
                let triple = key.triple(Order::Pos);
                if self.axioms.as_ref().is_some_and(|a| a.hides(&triple)) {
                    hidden += 1;
                    continue;
                }
                if !wanted {
                    continue;
                }
                // Do not read texts that RDF has no place for.
                if !Record::is_rdf(&triple) {
                    output.written.omitted += 1;
                    continue;
                }
                let [s, p, o, g] = &mut terms;
                let graph = match self.graph.name() {
                    Some(name) => Some(g.term(name).await?),
                    None => None,
                };
                output.record(Record {
                    subject: s.term(triple[0]).await?,
                    predicate: p.term(triple[1]).await?,
                    object: o.term(triple[2]).await?,
                    graph,
                })?;
            }
        }
        Ok((output.bytes, output.written, hidden))
    }
}
