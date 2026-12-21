//! Hands the findings of a tolerant closure to scratch storage.
use super::{
    finding::{Finding, FindingKind},
    id::{GraphId, Id},
    printer::Printer,
    storage::{EncodedTerm, Handle},
};
use crate::entailment::{Rdfs12Finding, Rdfs12FindingSink};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use std::io;

/// Records each distinct finding of one graph in storage, and prints it.
pub(super) struct Findings {
    pub storage: Handle,
    pub graph: GraphId,
    pub printer: Printer,
}
impl Findings {
    async fn iri(&self, iri: &str) -> io::Result<Id> {
        let node = oxrdf::NamedNode::new(iri).map_err(io::Error::other)?;
        let term = EncodedTerm::new(&node.into(), usize::MAX)?;
        self.storage.resolve(term).await
    }
    /// A finding about a triple of two datatypes.
    async fn datatypes(
        &self,
        kind: FindingKind,
        subject: RdfMappedDatatype,
        predicate: &str,
        object: RdfMappedDatatype,
    ) -> io::Result<Finding> {
        let member = self.iri(subject.iri()).await?;
        let statement = [
            member,
            self.iri(predicate).await?,
            self.iri(object.iri()).await?,
        ];
        Ok(Finding {
            graph: self.graph,
            kind,
            statement: Some(statement),
            member,
            datatypes: [object].into_iter().collect(),
        })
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
        if self.storage.report(finding).await? {
            eprintln!("{}", self.printer.finding(&finding).await?);
        }
        Ok(())
    }
}
