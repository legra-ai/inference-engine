use super::super::Rdfs12ClosureReport;
use crate::reasoning::{EqualityConflict, LiteralOccurrence, OwlViolation};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};
use serde::{Deserialize, Serialize};
use std::{error::Error, future::Future};

/// One statement or resource that conflicts with the datatype map, an equality that
/// cannot be, or facts that contradict each other by a rule.
///
/// A graph with a finding other than [`Self::UncheckedLiteral`] is inconsistent.
/// [`super::super::Rdfs12Closure::run_tolerant`] documents what the closure
/// keeps and what it withholds for each kind.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12Finding<T> {
    /// The lexical form is outside the lexical space of the literal's datatype,
    /// so the literal has no value.
    IllTypedLiteral {
        /// The literal, and the asserted triple in which it occurs.
        occurrence: LiteralOccurrence<T>,
        /// The literal's datatype.
        datatype: RdfMappedDatatype,
    },
    /// The interpreter refused the literal because of a size or representation
    /// bound. Whether it has a value is unknown; this is no evidence of an error.
    UncheckedLiteral {
        /// The literal, and the asserted triple in which it occurs.
        occurrence: LiteralOccurrence<T>,
        /// The literal's datatype.
        datatype: RdfMappedDatatype,
    },
    /// The rules type a literal by a datatype that does not contain its value.
    LiteralOutsideDatatype {
        /// The literal.
        literal: T,
        /// The datatype, for example the range of a property.
        datatype: RdfMappedDatatype,
        /// The triple with the literal as its object, when a range axiom gave
        /// this typing directly. `None` when it follows from a superclass.
        statement: Option<[T; 3]>,
    },
    /// A mapped datatype is typed as a value of a mapped datatype. It denotes its
    /// datatype, which is not a literal value.
    DatatypeAsValue {
        /// The datatype that is typed.
        member: RdfMappedDatatype,
        /// The datatype typing it.
        datatype: RdfMappedDatatype,
    },
    /// A mapped datatype is a subclass of another one that lacks some of its values.
    FalseDatatypeInclusion {
        /// The datatype stated to be the subclass.
        subset: RdfMappedDatatype,
        /// The datatype that lacks some of its values.
        superset: RdfMappedDatatype,
    },
    /// A resource is in mapped datatypes that share no value.
    EmptyValueIntersection {
        /// The resource.
        member: T,
        /// Its mapped datatypes in the closure.
        datatypes: RdfMappedDatatypeSet,
    },
    /// The facts make two terms equal that are stated to be different, or that are
    /// literals with different values. They stay apart.
    EqualityConflict(EqualityConflict<T>),
    /// Facts match an inconsistency rule of OWL 2 RL. All of them stay, and so does what
    /// follows from them.
    OwlViolation(OwlViolation<T>),
}

/// Receives the findings of one tolerant closure, one at a time.
///
/// The closure keeps no findings and does not cap their number. It can report
/// [`Rdfs12Finding::LiteralOutsideDatatype`], [`Rdfs12Finding::DatatypeAsValue`]
/// and [`Rdfs12Finding::FalseDatatypeInclusion`] more than once, because rules can
/// derive the same tuple repeatedly. A sink that counts findings must recognize
/// repeats, for example with keys in its own storage.
pub trait Rdfs12FindingSink: Send {
    /// Exact source term identity.
    type Term: Clone + Eq + Send + Sync;
    /// Storage failure; losing a finding aborts the closure.
    type Error: Error + Send + Sync + 'static;
    /// Accept one finding. The closure continues when this completes.
    fn record(
        &mut self,
        finding: Rdfs12Finding<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Counters of one completed tolerant closure.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12TolerantReport {
    /// Counters of the closure. Resources in datatypes without a common value are
    /// not counted as confined.
    pub closure: Rdfs12ClosureReport,
    /// Findings handed to the sink, repeats included. Zero means that the graph
    /// has the same closure as with [`super::super::Rdfs12Closure::run`].
    pub findings: u64,
}
