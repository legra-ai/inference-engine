use super::{Rdfs12Finding, Rdfs12FindingSink};
use crate::{
    entailment::rdf::{SelectedViolation, ViolationSink},
    reasoning::{
        LiteralOccurrence, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, Rdfs12SourceError,
        ReasoningError,
    },
};
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype};

/// Reports the literals without a known value while the source is inspected.
pub(super) struct Unvalued<'a, D> {
    pub sink: &'a mut D,
    pub findings: u64,
    /// Datatypes of the reported literals.
    pub datatypes: RdfMappedDatatypeSet,
}
impl<'a, D: Rdfs12FindingSink> Unvalued<'a, D> {
    pub fn new(sink: &'a mut D) -> Self {
        Self {
            sink,
            findings: 0,
            datatypes: RdfMappedDatatypeSet::EMPTY,
        }
    }
    async fn report(
        &mut self,
        datatype: RdfMappedDatatype,
        finding: Rdfs12Finding<D::Term>,
    ) -> Result<(), D::Error> {
        self.datatypes.insert(datatype);
        self.findings += 1;
        self.sink.record(finding).await
    }
}
// The inspection of the mandatory datatypes reports ill-typed literals only.
impl<D: Rdfs12FindingSink> Rdf12SourceDiagnosticSink for Unvalued<'_, D> {
    type Term = D::Term;
    type Error = D::Error;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<D::Term>) -> Result<(), D::Error> {
        let Rdf12SourceDiagnostic::IllTypedLiteral { occurrence, .. } = diagnostic else {
            unreachable!("literal inspection found something other than a literal")
        };
        // Only `xsd:string` restricts the characters of its literals.
        let datatype = RdfMappedDatatype::Default(Rdf12Datatype::String);
        let finding = Rdfs12Finding::IllTypedLiteral {
            occurrence,
            datatype,
        };
        self.report(datatype, finding).await
    }
}
impl<D: Rdfs12FindingSink> ViolationSink<D::Term, D::Error> for Unvalued<'_, D> {
    async fn record(
        &mut self,
        violation: SelectedViolation<D::Term>,
    ) -> Result<(), Rdfs12SourceError<D::Term, D::Error>> {
        let datatype = RdfMappedDatatype::Selected(violation.rule);
        let finding = Rdfs12Finding::IllTypedLiteral {
            occurrence: violation.occurrence,
            datatype,
        };
        let recorded = self.report(datatype, finding).await;
        Ok(recorded.map_err(ReasoningError::Storage)?)
    }
    async fn refused(
        &mut self,
        rule: RdfSelectedDatatype,
        occurrence: LiteralOccurrence<D::Term>,
        _: crate::entailment::NumericValueError<D::Error>,
    ) -> Result<(), Rdfs12SourceError<D::Term, D::Error>> {
        let datatype = RdfMappedDatatype::Selected(rule);
        let finding = Rdfs12Finding::UncheckedLiteral {
            occurrence,
            datatype,
        };
        let recorded = self.report(datatype, finding).await;
        Ok(recorded.map_err(ReasoningError::Storage)?)
    }
}
