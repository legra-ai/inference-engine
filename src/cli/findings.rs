//! Hands the findings of a tolerant closure to scratch storage.
use super::{
    finding::{Finding, FindingKind},
    id::{GraphId, Id},
    source::Store,
    store::Handle,
};
use crate::{
    entailment::{Rdfs12Finding, Rdfs12FindingSink},
    reasoning::{
        EqualityConflict, EqualityConflictReason, EqualityConflicts, OwlViolation,
        OwlViolationSink, ReasoningError,
    },
};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use std::io;

/// Records each distinct finding of one graph in storage.
pub(super) struct Findings {
    pub storage: Handle,
    pub graph: GraphId,
}
impl Findings {
    /// A finding about a triple of two datatypes.
    async fn datatypes(
        &self,
        kind: FindingKind,
        subject: RdfMappedDatatype,
        predicate: &str,
        object: RdfMappedDatatype,
    ) -> io::Result<Finding> {
        let member = self.storage.resolve_iri(subject.iri()).await?;
        let statement = [
            member,
            self.storage.resolve_iri(predicate).await?,
            self.storage.resolve_iri(object.iri()).await?,
        ];
        Ok(Finding {
            graph: self.graph,
            kind,
            statement: Some(statement),
            member,
            datatypes: [object].into_iter().collect(),
        })
    }
    fn equality(&self, conflict: &EqualityConflict<Id>) -> Finding {
        let [first, second] = conflict.terms;
        let [_, _, object] = conflict.statement;
        let statement_object = object == first || object == second;
        Finding {
            graph: self.graph,
            kind: match conflict.reason {
                EqualityConflictReason::DeclaredDifferent(_) => {
                    FindingKind::EqualButStatedDifferent
                }
                EqualityConflictReason::DifferentValues(_) => {
                    FindingKind::EqualLiteralsWithDifferentValues
                }
                EqualityConflictReason::FixedMeanings(_) => {
                    FindingKind::EqualTermsWithFixedMeanings
                }
                EqualityConflictReason::TooManyTerms(_) => FindingKind::TooManyContradictingTerms,
            },
            statement: Some(conflict.statement),
            // The subjects of an inverse functional property are not its objects.
            member: if statement_object { object } else { first },
            datatypes: RdfMappedDatatypeSet::EMPTY,
        }
    }
    async fn stored(&self, finding: Rdfs12Finding<Id>) -> io::Result<Finding> {
        use Rdfs12Finding as F;
        let at = |kind, statement, member, datatypes: RdfMappedDatatypeSet| Finding {
            graph: self.graph,
            kind,
            statement,
            member,
            datatypes,
        };
        let only = |datatype| [datatype].into_iter().collect();
        Ok(match finding {
            F::IllTypedLiteral {
                occurrence,
                datatype,
            } => at(
                FindingKind::IllTypedLiteral,
                Some(occurrence.root),
                occurrence.literal,
                only(datatype),
            ),
            F::UncheckedLiteral {
                occurrence,
                datatype,
            } => at(
                FindingKind::UncheckedLiteral,
                Some(occurrence.root),
                occurrence.literal,
                only(datatype),
            ),
            F::LiteralOutsideDatatype {
                literal,
                datatype,
                statement,
            } => at(
                FindingKind::LiteralOutsideDatatype,
                statement,
                literal,
                only(datatype),
            ),
            F::EmptyValueIntersection { member, datatypes } => {
                at(FindingKind::EmptyValueIntersection, None, member, datatypes)
            }
            F::EqualityConflict(conflict) => self.equality(&conflict),
            F::OwlViolation(violation) => Finding::of_violation(self.graph, &violation),
            F::DatatypeAsValue { member, datatype } => {
                let predicate = oxrdf::vocab::rdf::TYPE.as_str();
                self.datatypes(FindingKind::DatatypeAsValue, member, predicate, datatype)
                    .await?
            }
            F::FalseDatatypeInclusion { subset, superset } => {
                let predicate = oxrdf::vocab::rdfs::SUB_CLASS_OF.as_str();
                let kind = FindingKind::FalseDatatypeInclusion;
                self.datatypes(kind, subset, predicate, superset).await?
            }
        })
    }
}
impl Rdfs12FindingSink for Findings {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, finding: Rdfs12Finding<Id>) -> io::Result<()> {
        let finding = self.stored(finding).await?;
        self.storage.report(&finding).await
    }
}
/// The rules alone have no closure that hands the conflicts on.
impl EqualityConflicts<Store> for Findings {
    async fn record(
        &mut self,
        _: &mut Store,
        conflict: EqualityConflict<Id>,
    ) -> Result<(), ReasoningError<io::Error>> {
        let recorded = Rdfs12FindingSink::record(self, Rdfs12Finding::EqualityConflict(conflict));
        recorded.await.map_err(ReasoningError::Storage)
    }
}
impl OwlViolationSink for Findings {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, violation: OwlViolation<Id>) -> io::Result<()> {
        let finding = Finding::of_violation(self.graph, &violation);
        self.storage.report(&finding).await
    }
}
