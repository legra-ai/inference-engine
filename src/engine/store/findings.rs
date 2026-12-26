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
/// member and datatypes. No graph or statement comes before any.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct FindingRow([u64; Self::COLUMNS]);
pub(super) type FindingRun = ColumnRun<FindingRow, { FindingRow::COLUMNS }, Env>;
type FindingSession = ColumnSession<FindingRow, { FindingRow::COLUMNS }, Env>;
/// The findings of a run until now.
pub(super) struct FoundSoFar {
    pub all: FindingSession,
    /// Those of a graph that may be derived again.
    pub of_attempt: Option<FindingSession>,
    /// Those about conclusions of rules on a draft. Such a conclusion can be a temporary fact.
    pub of_drafts: Option<FindingSession>,
}
impl FoundSoFar {
    pub fn new(env: &Arc<Env>) -> Self {
        Self {
            all: env.sort_few(),
            of_attempt: None,
            of_drafts: None,
        }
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
            Mentions(finding.datatypes).to_bits(),
        ])
    }
}
impl FindingRow {
    pub const COLUMNS: usize = 7;

    pub fn finding(self) -> io::Result<Finding> {
        let [graph, kind, s, p, o, member, datatypes] = self.0;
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
            datatypes: Mentions::from_bits(datatypes).0,
        })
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
                    for (member, datatypes) in [(3, string), (3, json), (4, string)] {
                        findings.push(Finding {
                            graph,
                            kind,
                            statement,
                            member: id(member),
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
