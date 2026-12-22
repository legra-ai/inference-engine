//! Descriptions of contradictions for people.
use super::{
    id::{GraphId, Id},
    source::Store,
    store::Handle,
};
use crate::reasoning::{
    EqualityConflict, EqualityConflictReason, EqualityConflicts, Rdf12SourceDiagnostic,
    Rdf12SourceDiagnosticSink, ReasoningError,
};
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
    async fn equality(&self, conflict: EqualityConflict<Id>) -> io::Result<String> {
        use EqualityConflictReason as R;
        let [s, p, o] = conflict.statement;
        let ([first, second], why) = match conflict.reason {
            R::DeclaredDifferent(terms) => (terms, "are stated to be different"),
            R::DifferentValues(terms) => (terms, "have different values"),
            R::FixedMeanings(terms) => (terms, "each have a fixed meaning in RDF"),
            R::TooManyTerms(terms) => (
                terms,
                "are among terms that contradict each other, too many to find out which; \
                 raise --max-memory",
            ),
        };
        Ok(format!(
            "{} {} {} makes {} and {} equal, which {why}",
            self.text(s).await?,
            self.text(p).await?,
            self.text(o).await?,
            self.text(first).await?,
            self.text(second).await?,
        ))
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
            D::EqualityConflict(conflict) => self.equality(conflict).await?,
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
impl EqualityConflicts<Store> for Printer {
    async fn record(
        &mut self,
        _: &mut Store,
        conflict: EqualityConflict<Id>,
    ) -> Result<(), ReasoningError<io::Error>> {
        let diagnostic = Rdf12SourceDiagnostic::EqualityConflict(conflict);
        let printed = Rdf12SourceDiagnosticSink::record(self, diagnostic).await;
        printed.map_err(ReasoningError::Storage)?;
        Err(ReasoningError::Inconsistent)
    }
}
