//! Descriptions of findings and contradictions for people.
use super::{
    finding::{Finding, FindingKind},
    id::{GraphId, Id},
    storage::Handle,
};
use crate::reasoning::{Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink};
use std::io;

/// Printed prefix of one term, whose whole text can take a mebibyte.
const PRINTED_CHARACTERS: usize = 200;

pub(super) struct Printer {
    pub storage: Handle,
}
impl Printer {
    pub async fn text(&self, term: Id) -> io::Result<String> {
        let text = self.storage.text(term).await?;
        Ok(match text.char_indices().nth(PRINTED_CHARACTERS) {
            Some((end, _)) => format!("{}...", &text[..end]),
            None => text,
        })
    }
    pub async fn graph(&self, graph: GraphId) -> io::Result<String> {
        Ok(match graph.name() {
            None => "the default graph".to_owned(),
            Some(name) => format!("graph {}", self.text(name).await?),
        })
    }
    /// One line about one finding.
    pub async fn finding(&self, finding: &Finding) -> io::Result<String> {
        let member = self.text(finding.member).await?;
        // bounded: the finite datatype catalogue.
        let names: Vec<_> = finding
            .datatypes
            .iter()
            .map(|datatype| format!("<{}>", datatype.iri()))
            .collect();
        let names = names.join(", ");
        let mut line = match finding.kind {
            FindingKind::IllTypedLiteral => format!("ill-typed literal {member}"),
            FindingKind::UncheckedLiteral => format!("literal too large to check: {member}"),
            FindingKind::LiteralOutsideDatatype => {
                format!("{member} is typed by {names}, which does not contain its value")
            }
            FindingKind::DatatypeAsValue => {
                format!("the datatype {member} is typed as a value of {names}")
            }
            FindingKind::FalseDatatypeInclusion => format!(
                "{member} is stated to be a subclass of {names}, which lacks some of its values"
            ),
            FindingKind::EmptyValueIntersection => {
                format!("{member} is in datatypes without a common value: {names}")
            }
        };
        let about_datatypes = matches!(
            finding.kind,
            FindingKind::DatatypeAsValue | FindingKind::FalseDatatypeInclusion
        );
        if let Some([subject, predicate, _]) = finding.statement.filter(|_| !about_datatypes) {
            line += &format!(
                ", at {} {}",
                self.text(subject).await?,
                self.text(predicate).await?
            );
        }
        if finding.graph != GraphId::DEFAULT {
            line += &format!(", in {}", self.graph(finding.graph).await?);
        }
        Ok(line)
    }
    async fn contradiction(&self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<String> {
        use Rdf12SourceDiagnostic as D;
        Ok(match diagnostic {
            D::IllTypedLiteral { occurrence, .. }
            | D::SelectedIllTypedLiteral { occurrence, .. } => {
                format!("ill-typed literal {}", self.text(occurrence.literal).await?)
            }
            D::DatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::SelectedDatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::EmptyValueIntersection { member, datatypes } => {
                // bounded: the finite datatype catalogue.
                let names: Vec<_> = datatypes.iter().map(|d| format!("<{}>", d.iri())).collect();
                format!(
                    "{} is in datatypes without a common value: {}",
                    self.text(member).await?,
                    names.join(", ")
                )
            }
            D::DatatypeAsValue { member, datatype } => format!(
                "the datatype {} is typed as a value of <{}>",
                self.text(member).await?,
                datatype.iri()
            ),
            D::LiteralOutsideDatatype { literal, datatype } => format!(
                "{} is typed by <{}>, which does not contain its value",
                self.text(literal).await?,
                datatype.iri()
            ),
            D::FalseDatatypeInclusion { subset, superset } => format!(
                "<{}> is stated to be a subclass of <{}>, which lacks some of its values",
                subset.iri(),
                superset.iri()
            ),
        })
    }
}
/// Prints each contradiction of a strict run to stderr as it is found.
impl Rdf12SourceDiagnosticSink for Printer {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<()> {
        eprintln!("inconsistent: {}", self.contradiction(diagnostic).await?);
        Ok(())
    }
}
