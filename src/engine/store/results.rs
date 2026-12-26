//! What a complete run found, read back from scratch storage.
use super::{
    Env, Handle,
    findings::{FindingRow, FindingRun},
    overturned::OverturnedRun,
    owl_uses::{OwlUse, OwlUseRun, OwlUses},
    texts::TextReader,
};
use crate::engine::{
    finding::{Finding, FindingCounts},
    id::Id,
    unused::{UnusedOwl, UnusedTerm},
};
use sort_governor::ColumnCursor;
use std::{
    collections::{HashMap, VecDeque},
    io,
};

/// The findings of all graphs, and the counts of a run.
pub(crate) struct Results {
    pub(super) findings: FindingRun,
    pub(super) unused: OwlUseRun,
    pub(super) overturned: OverturnedRun,
    pub(super) storage: Handle,
}
/// Final counts of one successful run.
#[derive(Clone, Debug)]
pub(crate) struct Statistics {
    pub asserted: u64,
    pub inferred: u64,
    pub emitted: u64,
    pub omitted: u64,
    /// Inferred facts left out because they hold in every graph.
    pub hidden: u64,
    pub findings: FindingCounts,
    /// The findings to show.
    // bounded: `FirstFindings::COUNT`.
    pub first_findings: Vec<Finding>,
    /// The statements of OWL that the selected rules do not use.
    pub unused: UnusedOwl,
    /// The most bytes that the scratch files had together.
    pub scratch: u64,
}
impl Results {
    /// Whether there is no problem. Statements without effect are none.
    pub fn has_no_findings(&self) -> bool {
        self.findings.is_empty() && self.overturned.is_empty()
    }
    /// The problems, in the order of a report.
    pub fn findings(&self) -> FindingReader {
        FindingReader::new(&self.findings, &self.storage)
    }
    /// The statements without effect, by term, reason and graph.
    pub fn unused(&self) -> UnusedReader {
        UnusedReader {
            uses: OwlUses::new(&self.unused),
            waiting: VecDeque::new(),
            texts: self.texts(),
        }
    }
    pub async fn statistics(&self) -> io::Result<Statistics> {
        let shared = &self.storage.0;
        let (findings, first_findings) = FindingRow::overview(&self.findings).await?;
        let unused = OwlUse::overview(&self.unused, self.texts()).await?;
        let totals = shared.totals();
        Ok(Statistics {
            asserted: totals.asserted,
            inferred: totals.inferred - totals.hidden,
            hidden: totals.hidden,
            emitted: totals.written.facts,
            omitted: totals.written.omitted,
            findings,
            first_findings,
            unused,
            scratch: shared.env.disk.peak(),
        })
    }
    fn texts(&self) -> TextReader {
        TextReader::new(self.storage.0.lexicon.texts())
    }
}

/// A finding with its terms in N-Triples syntax.
pub(crate) struct ReportedFinding {
    pub finding: Finding,
    // bounded: the at most five terms of one finding.
    texts: HashMap<Id, String>,
}
impl ReportedFinding {
    /// The text of one of the terms of the finding.
    pub fn text(&self, term: Id) -> &str {
        &self.texts[&term]
    }
}
/// Reads findings one by one. The texts of those that follow are fetched together.
pub(crate) struct FindingReader {
    rows: ColumnCursor<FindingRow, { FindingRow::COLUMNS }, Env>,
    // bounded: one block of rows.
    waiting: VecDeque<Finding>,
    texts: TextReader,
}
impl FindingReader {
    pub(super) fn new(findings: &FindingRun, storage: &Handle) -> Self {
        Self {
            rows: findings.cursor(),
            waiting: VecDeque::new(),
            texts: TextReader::new(storage.0.lexicon.texts()),
        }
    }
    pub async fn next(&mut self) -> io::Result<Option<ReportedFinding>> {
        if self.waiting.is_empty() {
            let Some(rows) = self.rows.next().await? else {
                return Ok(None);
            };
            let rows = rows.iter().map(|row| row.finding());
            self.waiting = rows.collect::<io::Result<_>>()?;
            let terms = self.waiting.iter().flat_map(Finding::terms);
            self.texts.fetch(terms).await?;
        }
        let Some(finding) = self.waiting.pop_front() else {
            return Ok(None);
        };
        let mut texts = HashMap::new();
        for id in finding.terms() {
            texts.insert(id, self.texts.get(id).await?.to_owned());
        }
        Ok(Some(ReportedFinding { finding, texts }))
    }
}

/// Statements of one graph with one term of OWL that the rules do not use. The terms are in
/// N-Triples syntax.
pub(crate) struct ReportedUse {
    pub term: String,
    /// The first subject.
    pub subject: String,
    pub graph: Option<String>,
    pub unused: UnusedTerm,
}
pub(crate) struct UnusedReader {
    uses: OwlUses,
    // bounded: `TOGETHER`.
    waiting: VecDeque<OwlUse>,
    texts: TextReader,
}
impl UnusedReader {
    /// Those whose texts are fetched together.
    const TOGETHER: usize = 1024;

    pub async fn next(&mut self) -> io::Result<Option<ReportedUse>> {
        if self.waiting.is_empty() {
            while self.waiting.len() < Self::TOGETHER
                && let Some(next) = self.uses.next().await?
            {
                self.waiting.push_back(next);
            }
            let terms = self.waiting.iter().flat_map(OwlUse::terms);
            self.texts.fetch(terms).await?;
        }
        let Some(one) = self.waiting.pop_front() else {
            return Ok(None);
        };
        let term = self.texts.get(one.term).await?.to_owned();
        let subject = self.texts.get(one.subject).await?.to_owned();
        let graph = match one.graph {
            Some(graph) => Some(self.texts.get(graph).await?.to_owned()),
            None => None,
        };
        Ok(Some(ReportedUse {
            unused: UnusedTerm::new(&term, one.value, one.statements),
            term,
            subject,
            graph,
        }))
    }
}
