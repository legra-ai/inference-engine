//! The statements of the input with a term of OWL that the selected rules do not use,
//! counted outside of memory (ADR 0020).
use super::{
    Env, batch::Batch, lexicon::Lexicon, maximum::Maximum, service::Shared, texts::TextReader,
};
use crate::{
    engine::{
        id::Id,
        unused::{Doubt, OwlReading, UnusedOwl, UnusedTerm},
    },
    reasoning::Cardinality,
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::io;

/// The term, whether only the value is not read, the graph or 0, the subject and the
/// object. Each statement counts once.
type Row = [u64; 5];
pub(super) type OwlUseSession = ColumnSession<Row, 5, Env>;
pub(super) type OwlUseRun = ColumnRun<Row, 5, Env>;

impl OwlReading {
    /// The statements of a batch that the rules do not use. `ids` are its terms.
    ///
    /// Each distinct term is looked at once. The statements are read only if one of the
    /// terms can be unused, so other input costs no more than that.
    pub(super) fn unused(
        &self,
        batch: &Batch,
        ids: &[Id],
        lexicon: &Lexicon,
    ) -> io::Result<Vec<Row>> {
        const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
        // bounded: the terms of one batch.
        let mut doubts = Vec::new();
        let mut rdf_type = None;
        for index in 0..batch.len() as u32 {
            let text = batch.text(index);
            if text == TYPE {
                rdf_type = Some(index);
            } else if let Some(doubt) = self.doubt(text) {
                doubts.resize(index as usize, None);
                doubts.push(Some(doubt));
            }
        }
        // bounded: the statements of one batch.
        let mut rows = Vec::new();
        if doubts.is_empty() {
            return Ok(rows);
        }
        for row in &batch.rows {
            let [s, p, o] = row.triple;
            let term = if Some(p) == rdf_type { o } else { p };
            let Some(Some(doubt)) = doubts.get(term as usize) else {
                continue;
            };
            let value = *doubt == Doubt::Value;
            // Rules compare a maximum with 0 and 1 only.
            if value
                && let Some(maximum) = Maximum::of(ids[o as usize])
                && maximum.cardinality(batch.text(o).to_owned(), lexicon)? != Cardinality::Other
            {
                continue;
            }
            let [term, s, o] = [term, s, o].map(|index| ids[index as usize].number());
            // No term has the number 0.
            let graph = row.graph.map_or(0, |graph| ids[graph as usize].number());
            rows.push([term, u64::from(value), graph, s, o]);
        }
        Ok(rows)
    }
}
impl Shared {
    /// Count the statements of a batch that the rules do not use. A run that finds no
    /// problems in data has no report for them either.
    pub async fn count_unused(&self, batch: &Batch, ids: &[Id]) -> io::Result<()> {
        let Some(selection) = &self.checked else {
            return Ok(());
        };
        let reading = self.reading.get_or_init(|| {
            let named = self.named.get().into_iter();
            OwlReading::new(selection, named.flat_map(|named| named.iris()))
        });
        let rows = reading.unused(batch, ids, &self.lexicon)?;
        if !rows.is_empty() {
            self.owl_uses.lock().await.extend(&rows).await?;
        }
        Ok(())
    }
}

/// The statements of one graph with one term, for one reason.
pub(super) struct OwlUse {
    pub term: Id,
    /// Whether only the value is not read.
    pub value: bool,
    pub graph: Option<Id>,
    /// The first subject.
    pub subject: Id,
    pub statements: u64,
}
impl OwlUse {
    pub fn terms(&self) -> impl Iterator<Item = Id> {
        [self.term, self.subject].into_iter().chain(self.graph)
    }
    /// What is not used in all graphs together.
    pub async fn overview(uses: &OwlUseRun, mut texts: TextReader) -> io::Result<UnusedOwl> {
        let mut all = UnusedOwl::default();
        let mut uses = OwlUses::new(uses);
        let mut last: Option<Self> = None;
        while let Some(next) = uses.next().await? {
            match &mut last {
                Some(last) if last.term == next.term && last.value == next.value => {
                    last.statements += next.statements;
                }
                _ => {
                    if let Some(done) = last.replace(next) {
                        all.add(done.named(&mut texts).await?);
                    }
                }
            }
        }
        if let Some(done) = last {
            all.add(done.named(&mut texts).await?);
        }
        Ok(all)
    }
    async fn named(&self, texts: &mut TextReader) -> io::Result<UnusedTerm> {
        let term = texts.get(self.term).await?;
        Ok(UnusedTerm::new(term, self.value, self.statements))
    }
}
/// Reads the counts by term, reason and graph.
pub(super) struct OwlUses {
    rows: ColumnCursor<Row, 5, Env>,
}
impl OwlUses {
    pub fn new(uses: &OwlUseRun) -> Self {
        Self {
            rows: uses.cursor(),
        }
    }
    pub async fn next(&mut self) -> io::Result<Option<OwlUse>> {
        let mut found: Option<OwlUse> = None;
        let mut group = None;
        while let Some(rows) = self.rows.fill().await? {
            let [term, value, graph, subject, _] = rows[0];
            let key = *group.get_or_insert([term, value, graph]);
            let same = rows.partition_point(|row| row[..3] <= key[..]);
            if same == 0 {
                break;
            }
            self.rows.consume(same);
            let found = found.get_or_insert_with(|| OwlUse {
                term: Id::from_number(term),
                value: value != 0,
                graph: (graph != 0).then(|| Id::from_number(graph)),
                subject: Id::from_number(subject),
                statements: 0,
            });
            found.statements += same as u64;
        }
        Ok(found)
    }
}
