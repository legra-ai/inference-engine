//! Rules with a `NOT` or `GROUP` that later facts made wrong, of any number of graphs.
use super::{Env, Handle, Results, service::Shared, texts::TextReader};
use crate::{
    engine::id::{GraphId, Id},
    reasoning::{OverturnedNegation, OverturnedPart, RuleReference},
};
use datalog_structural_model::RuleIndex;
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{collections::VecDeque, io, sync::PoisonError};

/// The graph or 0, the rule, whether it is a group, the place of the fact, and the fact. A
/// group without such a fact has one row with zeros. No term has the number 0.
type Row = [u64; 7];
pub(super) type OverturnedSession = ColumnSession<Row, 7, Env>;
pub(super) type OverturnedRun = ColumnRun<Row, 7, Env>;

impl Shared {
    /// Keep the findings of the graph that comes next apart, as it can be derived again.
    async fn set_findings_apart(&self) -> io::Result<()> {
        let mut findings = self.findings.lock().await;
        findings.close_graph(&self.env).await?;
        findings.of_attempt = Some(self.env.sort_few());
        Ok(())
    }
}
impl Handle {
    /// The next graph can turn out to have a wrong conclusion. Until [`Self::end_attempt`],
    /// what is found is about this attempt only.
    pub async fn start_attempt(&self) -> io::Result<()> {
        self.0.set_findings_apart().await
    }
    /// Take over what the attempt found, or forget it.
    pub async fn end_attempt(&self, is_right: bool) -> io::Result<()> {
        let mut findings = self.0.findings.lock().await;
        findings.close_graph(&self.0.env).await?;
        if let Some(found) = findings.of_attempt.take()
            && is_right
        {
            findings.all.push_run(found.finish().await?);
        }
        Ok(())
    }
    /// Keep the part of a rule that is wrong, for whoever closes the graph.
    pub fn keep_overturned(&self, negation: OverturnedNegation<Id>) {
        let kept = self.0.overturned.lock();
        *kept.unwrap_or_else(PoisonError::into_inner) = Some(negation);
    }
    pub fn take_overturned(&self) -> Option<OverturnedNegation<Id>> {
        let kept = self.0.overturned.lock();
        kept.unwrap_or_else(PoisonError::into_inner).take()
    }
    /// Keep for the report that a graph has no conclusions of the rule files.
    pub async fn report_overturned(
        &self,
        graph: GraphId,
        negation: &OverturnedNegation<Id>,
    ) -> io::Result<()> {
        let RuleReference::Program(rule) = negation.rule else {
            return Err(io::Error::other("only a rule of the caller has a NOT"));
        };
        let start = [
            graph.name().map_or(0, Id::number),
            rule.get() as u64,
            u64::from(negation.part == OverturnedPart::Group),
        ];
        let row = |(place, [s, p, o]): (u64, [u64; 3])| {
            let [graph, rule, part] = start;
            [graph, rule, part, place, s, p, o]
        };
        let facts = negation.facts.iter().map(|fact| fact.map(Id::number));
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut rows: Vec<Row> = (0..).zip(facts).map(row).collect();
        if rows.is_empty() {
            rows.push(row((0, [0; 3])));
        }
        Ok(self.0.overturned_rules.lock().await.extend(&rows).await?)
    }
}

/// A graph without the conclusions of the rule files, and why.
pub(crate) struct ReportedOverturned {
    pub rule: RuleReference,
    pub part: OverturnedPart,
    /// The facts that match the `NOT`, in N-Triples syntax.
    // bounded: the patterns of one `NOT` or `GROUP`.
    pub facts: Vec<[String; 3]>,
    /// The name of the graph in N-Triples syntax.
    pub graph: Option<String>,
}
impl ReportedOverturned {
    pub async fn new(
        storage: &Handle,
        graph: GraphId,
        negation: &OverturnedNegation<Id>,
    ) -> io::Result<Self> {
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut facts = Vec::new();
        for [s, p, o] in negation.facts.iter().copied() {
            let [s, p, o] = [storage.text(s), storage.text(p), storage.text(o)];
            facts.push([s.await?, p.await?, o.await?]);
        }
        Ok(Self {
            rule: negation.rule,
            part: negation.part,
            facts,
            graph: match graph.name() {
                Some(name) => Some(storage.text(name).await?),
                None => None,
            },
        })
    }
}
/// Reads them in the order of the graphs.
pub(crate) struct OverturnedReader {
    rows: ColumnCursor<Row, 7, Env>,
    // bounded: two blocks of rows.
    waiting: VecDeque<Row>,
    texts: TextReader,
}
impl Results {
    /// The graphs without the conclusions of the rule files.
    pub fn overturned(&self) -> OverturnedReader {
        OverturnedReader {
            rows: self.overturned.cursor(),
            waiting: VecDeque::new(),
            texts: TextReader::new(self.storage.0.lexicon.texts()),
        }
    }
}
impl OverturnedReader {
    async fn peek(&mut self) -> io::Result<Option<Row>> {
        if self.waiting.is_empty()
            && let Some(rows) = self.rows.next().await?
        {
            self.waiting.extend(rows);
        }
        Ok(self.waiting.front().copied())
    }
    async fn text(&mut self, number: u64) -> io::Result<String> {
        Ok(self.texts.get(Id::from_number(number)).await?.to_owned())
    }
    pub async fn next(&mut self) -> io::Result<Option<ReportedOverturned>> {
        let Some([graph, rule, part, ..]) = self.peek().await? else {
            return Ok(None);
        };
        let mut found = ReportedOverturned {
            rule: RuleReference::Program(RuleIndex::new(rule as usize)),
            part: match part {
                0 => OverturnedPart::Not,
                _ => OverturnedPart::Group,
            },
            facts: Vec::new(),
            graph: match graph {
                0 => None,
                name => Some(self.text(name).await?),
            },
        };
        // Each graph has one rule here: the first that is wrong.
        while let Some([of, _, _, _, s, p, o]) = self.peek().await?
            && of == graph
        {
            self.waiting.pop_front();
            if s != 0 {
                let fact = [
                    self.text(s).await?,
                    self.text(p).await?,
                    self.text(o).await?,
                ];
                found.facts.push(fact);
            }
        }
        Ok(Some(found))
    }
}
