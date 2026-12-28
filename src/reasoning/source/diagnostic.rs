use crate::reasoning::{
    DatatypeConflict, DatatypeConflictSink, EqualityConflict, LexicalViolation, LiteralOccurrence,
    NumericDatatypeConflict, NumericDatatypeConflictSink, OwlViolation,
};
use rdf_reasoning::{RdfSelectedDatatype, RdfSelectedValueError};
use serde::{Deserialize, Serialize};
use std::{error::Error, future::Future, num::NonZeroU64};

/// Non-RDF evidence about the selected source, never target augmentation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub enum Rdf12SourceDiagnostic<T> {
    /// One member belongs to two disjoint recognized default datatype classes.
    DatatypeConflict(DatatypeConflict<T>),
    /// A recognized literal has no denotation under the selected default map.
    /// Its entire payload passed transport/UTF-8 inspection through EOF.
    IllTypedLiteral {
        /// Exact source key, original root and recursive occurrence path.
        occurrence: LiteralOccurrence<T>,
        /// Exact complete lexical byte count, without retaining the payload.
        lexical_bytes: u64,
        /// First violation reported by the shared lexical semantics.
        violation: LexicalViolation,
    },
    /// An explicitly selected literal has no value; its payload reached EOF.
    SelectedIllTypedLiteral {
        /// Selected datatype whose lexical space excludes the form.
        rule: RdfSelectedDatatype,
        /// Exact source key, original root and recursive occurrence path.
        occurrence: LiteralOccurrence<T>,
        /// Exact complete lexical byte count, without retaining the payload.
        lexical_bytes: u64,
        /// Shared ill-typed lexical evidence.
        error: RdfSelectedValueError,
    },
    /// One member belongs to a selected datatype and a disjoint datatype.
    SelectedDatatypeConflict(NumericDatatypeConflict<T>),
    /// A resource is typed by mapped datatypes whose value spaces share no value.
    EmptyValueIntersection {
        /// The typed resource.
        member: T,
        /// Its mapped datatypes in the closure.
        datatypes: rdf_reasoning::RdfMappedDatatypeSet,
    },
    /// A mapped datatype IRI is typed by a mapped datatype. It denotes its
    /// datatype, which is not a literal value.
    DatatypeAsValue {
        /// The datatype IRI term.
        member: T,
        /// A mapped datatype typing it.
        datatype: rdf_reasoning::RdfMappedDatatype,
    },
    /// The closure types a recognized literal by a datatype whose value space
    /// does not contain the literal's value.
    LiteralOutsideDatatype {
        /// The literal term.
        literal: T,
        /// The mapped datatype typing it.
        datatype: rdf_reasoning::RdfMappedDatatype,
    },
    /// The closure states that one mapped datatype is a subclass of another
    /// whose value space does not contain all its values.
    FalseDatatypeInclusion {
        /// The datatype stated to be the subclass.
        subset: rdf_reasoning::RdfMappedDatatype,
        /// The datatype missing some of its values.
        superset: rdf_reasoning::RdfMappedDatatype,
    },
    /// The facts make two terms equal that cannot be.
    EqualityConflict(EqualityConflict<T>),
    /// Facts match an inconsistency rule of OWL 2 RL.
    OwlViolation(OwlViolation<T>),
}

/// Caller-owned streamed/spilled source diagnostics, separate from RDF scratch.
pub trait Rdf12SourceDiagnosticSink: Send {
    /// Exact source term identity.
    type Term: Clone + Eq + Send + Sync;
    /// Storage failure; losing a diagnostic aborts the operation.
    type Error: Error + Send + Sync + 'static;
    /// Stage one diagnostic with caller-owned source snapshot/graph provenance.
    /// Any later failure invalidates all partial diagnostics and inferred output.
    fn record(
        &mut self,
        diagnostic: Rdf12SourceDiagnostic<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Explicit aggregate caps for source literal preflight, before inference.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceLiteralLimits {
    pub(super) occurrences: NonZeroU64,
    pub(super) diagnostics: NonZeroU64,
    pub(super) bytes: u64,
}
impl SourceLiteralLimits {
    /// Set examined occurrences, semantic diagnostics and total lexical bytes.
    /// Zero bytes admits only empty payloads, each verified through an EOF probe.
    pub const fn new(occurrences: NonZeroU64, diagnostics: NonZeroU64, bytes: u64) -> Self {
        Self {
            occurrences,
            diagnostics,
            bytes,
        }
    }
    /// Examined occurrence cap.
    pub(crate) const fn occurrences(&self) -> NonZeroU64 {
        self.occurrences
    }
    /// Semantic diagnostic cap.
    pub(crate) const fn diagnostics(&self) -> NonZeroU64 {
        self.diagnostics
    }
}

pub(crate) struct ConflictSink<'a, D>(pub &'a mut D);
impl<D: Rdf12SourceDiagnosticSink> NumericDatatypeConflictSink for ConflictSink<'_, D> {
    type Term = D::Term;
    type Error = D::Error;
    async fn record(&mut self, conflict: NumericDatatypeConflict<D::Term>) -> Result<(), D::Error> {
        self.0
            .record(Rdf12SourceDiagnostic::SelectedDatatypeConflict(conflict))
            .await
    }
}
impl<D: Rdf12SourceDiagnosticSink> DatatypeConflictSink for ConflictSink<'_, D> {
    type Term = D::Term;
    type Error = D::Error;
    async fn record(&mut self, conflict: DatatypeConflict<D::Term>) -> Result<(), D::Error> {
        self.0
            .record(Rdf12SourceDiagnostic::DatatypeConflict(conflict))
            .await
    }
}
