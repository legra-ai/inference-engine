//! The data quality findings of all graphs, sorted outside of memory.
use super::{
    Env,
    owl_uses::{OwlUse, OwlUseRun, OwlUses},
    texts::{TextReader, Texts},
    writer::Writer,
};
use crate::cli::{
    datatypes::Mentions,
    finding::{Finding, FindingCounts, FindingKind, FirstFindings},
    id::{GraphId, Id},
    metadata::{Metadata, Report},
    output::{Output, Style, Written},
    unused::UnusedTerm,
};
use sort_governor::{ColumnRow, ColumnRun};
use std::{collections::HashMap, io, sync::Arc};

/// One finding as numbers, in the order of a report: by graph, kind, statement,
/// member and datatypes. No graph or statement comes before any.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct FindingRow([u64; Self::COLUMNS]);
pub(super) type FindingRun = ColumnRun<FindingRow, { FindingRow::COLUMNS }, Env>;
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

    fn finding(self) -> io::Result<Finding> {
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

/// Writes the metadata of a run.
pub(super) struct Description<'a> {
    pub style: Style,
    pub writer: &'a Writer,
    pub texts: &'a Arc<Texts>,
}
impl Description<'_> {
    pub async fn write(
        &self,
        metadata: &Metadata,
        findings: &FindingRun,
        unused: &OwlUseRun,
    ) -> io::Result<Written> {
        const PART: usize = 64 * 1024;
        let mut output = Output::new(self.style);
        let mut statements = metadata.statements(&mut output);
        metadata.describe(&mut statements)?;
        let sightings = statements.into_sightings();
        if metadata.has_report() {
            let conforms = findings.is_empty() && sightings.is_empty();
            let mut report = Report::start(metadata, &mut output, conforms)?;
            for sighting in &sightings {
                report.personal(&mut output, sighting)?;
            }
            let mut reader = TextReader::new(self.texts);
            let mut rows = findings.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: the terms of one block of rows.
                let rows: Vec<_> = rows.iter().map(|row| row.finding()).collect();
                let rows = rows.into_iter().collect::<io::Result<Vec<_>>>()?;
                let terms: Vec<_> = rows.iter().flat_map(Self::terms).collect();
                reader.expect(&Arc::new(self.texts.fetch(&terms).await?));
                for finding in rows {
                    // bounded: the at most five terms of one finding.
                    let mut texts = HashMap::new();
                    for id in Self::terms(&finding) {
                        texts.insert(id, reader.get(id).await?.to_owned());
                    }
                    report.result(&mut output, &finding, |id| texts[&id].as_str())?;
                    if output.bytes.len() >= PART {
                        let bytes = std::mem::take(&mut output.bytes);
                        self.writer.write(bytes).await?;
                    }
                }
            }
            self.unused(&mut report, &mut output, unused).await?;
        }
        self.writer.write(output.bytes).await?;
        Ok(output.written)
    }
    /// What the rules do not use, after all problems.
    async fn unused(
        &self,
        report: &mut Report<'_>,
        output: &mut Output,
        unused: &OwlUseRun,
    ) -> io::Result<()> {
        const TOGETHER: usize = 1024;
        let mut reader = TextReader::new(self.texts);
        let mut uses = OwlUses::new(unused);
        loop {
            // bounded: `TOGETHER`.
            let mut some = Vec::new();
            while some.len() < TOGETHER
                && let Some(next) = uses.next().await?
            {
                some.push(next);
            }
            if some.is_empty() {
                return Ok(());
            }
            reader.fetch(some.iter().flat_map(OwlUse::terms)).await?;
            for one in some {
                let term = reader.get(one.term).await?.to_owned();
                let subject = reader.get(one.subject).await?.to_owned();
                let graph = match one.graph {
                    Some(graph) => Some(reader.get(graph).await?),
                    None => None,
                };
                let message = UnusedTerm::new(&term, one.value, one.statements).message();
                report.unused(output, [&subject, &term], graph, &message)?;
            }
            let bytes = std::mem::take(&mut output.bytes);
            self.writer.write(bytes).await?;
        }
    }
    fn terms(finding: &Finding) -> impl Iterator<Item = Id> {
        let statement = finding.statement.into_iter().flatten();
        statement
            .chain([finding.member])
            .chain(finding.graph.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::id::TermClass;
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
