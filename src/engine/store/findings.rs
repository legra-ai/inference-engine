//! The data quality findings of all graphs, sorted outside of memory.
use super::Env;
use crate::engine::{
    datatypes::Mentions,
    finding::{Finding, FindingCounts, FindingKind, FirstFindings},
    id::{GraphId, Id},
};
use sort_governor::{ColumnRow, ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// One finding as numbers, in the order of a report: by graph, kind, statement,
/// member, the other term and datatypes. No graph or statement comes before any.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct FindingRow([u64; Self::COLUMNS]);
pub(super) type FindingRun = ColumnRun<FindingRow, { FindingRow::COLUMNS }, Env>;
type FindingSession = ColumnSession<FindingRow, { FindingRow::COLUMNS }, Env>;
/// The findings of a run until now.
pub(super) struct FoundSoFar {
    pub all: FindingSession,
    /// Those of the graph that is closed now. Its literals can still get another spelling.
    pub of_graph: FindingSession,
    /// Those of a graph that may be derived again.
    pub of_attempt: Option<FindingSession>,
    /// Those about conclusions of rules on a draft. Such a conclusion can be a temporary fact.
    pub of_drafts: Option<FindingSession>,
}
impl FoundSoFar {
    pub fn new(env: &Arc<Env>) -> Self {
        Self {
            all: env.sort_few(),
            of_graph: env.sort_few(),
            of_attempt: None,
            of_drafts: None,
        }
    }
    /// Count what was found about a graph that is complete, or that is given up.
    pub async fn close_graph(&mut self, env: &Arc<Env>) -> io::Result<()> {
        let found = std::mem::replace(&mut self.of_graph, env.sort_few());
        self.add(found.finish().await?);
        Ok(())
    }
    pub fn add(&mut self, found: FindingRun) {
        self.of_attempt
            .as_mut()
            .unwrap_or(&mut self.all)
            .push_run(found);
    }
}
impl ColumnRow<{ FindingRow::COLUMNS }> for FindingRow {
    fn columns(&self) -> [u64; Self::COLUMNS] {
        self.0
    }
    fn from_columns(columns: [u64; Self::COLUMNS]) -> Self {
        Self(columns)
    }
}
impl From<&Finding> for FindingRow {
    fn from(finding: &Finding) -> Self {
        let kind = 2 * finding.kind as u64 + u64::from(finding.statement.is_some());
        let [s, p, o] = finding.statement.unwrap_or([Id::MIN; 3]).map(Id::number);
        Self([
            // No term has the number 0.
            finding.graph.name().map_or(0, Id::number),
            kind,
            s,
            p,
            o,
            finding.member.number(),
            finding.other.map_or(0, Id::number),
            Mentions(finding.datatypes).to_bits(),
        ])
    }
}
impl FindingRow {
    /// The first column of the statement.
    const STATEMENT: usize = 2;
    /// The columns of the two terms.
    const MEMBER: usize = 5;
    const OTHER: usize = 6;
    pub const COLUMNS: usize = 8;

    pub fn finding(self) -> io::Result<Finding> {
        let [graph, kind, s, p, o, member, other, datatypes] = self.0;
        let malformed = || io::Error::new(io::ErrorKind::InvalidData, "malformed finding");
        let known = FindingKind::ALL.get((kind / 2) as usize);
        Ok(Finding {
            graph: match graph {
                0 => GraphId::DEFAULT,
                name => GraphId::named(Id::from_number(name)),
            },
            kind: *known.ok_or_else(malformed)?,
            statement: (kind % 2 == 1).then(|| [s, p, o].map(Id::from_number)),
            member: Id::from_number(member),
            other: (other != 0).then(|| Id::from_number(other)),
            datatypes: Mentions::from_bits(datatypes).0,
        })
    }
    /// The findings to show. A statement can make many terms equal that are different, and
    /// then two of them for each finding would be as many as their pairs. So each term is
    /// shown with the first term that it cannot equal. All terms are there, and there are no
    /// more findings than terms.
    pub async fn shown(findings: FindingRun, env: &Arc<Env>) -> io::Result<FindingRun> {
        let mut shown: FindingSession = env.sort_few();
        // Each pair twice, so that every term comes first once.
        let mut both: FindingSession = env.sort_few();
        let mut rows = findings.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let (pairs, others): (Vec<Self>, Vec<_>) =
                rows.iter().partition(|row| row.0[Self::OTHER] != 0);
            shown.extend(&others).await?;
            both.extend(&pairs).await?;
            // bounded: one block of rows.
            let turned: Vec<_> = pairs.into_iter().map(Self::turned).collect();
            both.extend(&turned).await?;
        }
        let both = both.finish().await?;
        let mut last = None;
        let mut rows = both.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut first = Vec::new();
            for row in rows {
                // The statement and the term.
                let [graph, kind, s, p, o, term, ..] = row.0;
                let about = Some([graph, kind, s, p, o, term]);
                if last != about {
                    last = about;
                    let in_order = row.0[Self::MEMBER] < row.0[Self::OTHER];
                    first.push(if in_order { *row } else { row.turned() });
                }
            }
            shown.extend(&first).await?;
        }
        Ok(shown.finish().await?)
    }
    /// Whether it is about this graph.
    pub fn is_about(&self, graph: GraphId) -> bool {
        self.0[0] == graph.name().map_or(0, Id::number)
    }
    pub fn is_about_equal_terms(&self) -> bool {
        let kind = FindingKind::ALL.get((self.0[1] / 2) as usize);
        kind.is_some_and(|kind| kind.is_about_equal_terms())
    }
    /// The terms of the statement, and the two others. No term has the number 0.
    pub fn terms(&mut self) -> impl Iterator<Item = &mut u64> {
        self.0[Self::STATEMENT..=Self::OTHER]
            .iter_mut()
            .filter(|term| **term != 0)
    }
    /// With the two terms in the other order.
    const fn turned(mut self) -> Self {
        self.0.swap(Self::MEMBER, Self::OTHER);
        self
    }
    /// Count the findings, and pick the first ones.
    pub async fn overview(findings: &FindingRun) -> io::Result<(FindingCounts, Vec<Finding>)> {
        let mut counts = FindingCounts::default();
        let mut first = FirstFindings::default();
        let mut rows = findings.cursor();
        while let Some(rows) = rows.next().await? {
            for row in rows {
                let finding = row.finding()?;
                counts.add(finding.kind);
                first.add(finding);
            }
        }
        Ok((counts, first.into_findings()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::id::TermClass;
    use rdf_reasoning::RdfMappedDatatypeSet;

    fn id(ordinal: u64) -> Id {
        Id::new(ordinal, TermClass::Iri).unwrap()
    }
    #[test]
    fn a_finding_survives_its_stored_form_whose_order_is_that_of_the_report() {
        let datatypes = |iri: &str| -> RdfMappedDatatypeSet { Mentions::of_iri(iri).0 };
        let string = datatypes("http://www.w3.org/2001/XMLSchema#string");
        let json = datatypes("http://www.w3.org/1999/02/22-rdf-syntax-ns#JSON");
        let mut findings = Vec::new();
        for graph in [
            GraphId::DEFAULT,
            GraphId::named(id(1)),
            GraphId::named(id(9)),
        ] {
            for kind in FindingKind::ALL {
                for statement in [
                    None,
                    Some([id(1), id(2), id(3)]),
                    Some([id(1), id(3), id(2)]),
                ] {
                    let members = [
                        (3, None, string),
                        (3, None, json),
                        (3, Some(4), string),
                        (3, Some(5), string),
                        (4, None, string),
                    ];
                    for (member, other, datatypes) in members {
                        findings.push(Finding {
                            graph,
                            kind,
                            statement,
                            member: id(member),
                            other: other.map(id),
                            datatypes,
                        });
                    }
                }
            }
        }
        let rows: Vec<_> = findings.iter().map(FindingRow::from).collect();
        assert!(rows.is_sorted_by(|a, b| a < b));
        for (row, finding) in rows.iter().zip(&findings) {
            let row = FindingRow::from_columns(row.columns());
            assert_eq!(row.finding().unwrap(), *finding);
        }
    }
}
