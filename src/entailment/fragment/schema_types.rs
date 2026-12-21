use super::Rdfs12FragmentRestriction;
use crate::{
    entailment::EntailmentReport,
    reasoning::{Rdf12SourceDiagnostic, RunReport, TermOccurrence},
};
use serde::{Deserialize, Serialize};

/// Completed ordinary-schema model admission and default-map literal inspection.
///
/// This observation applies only to the immutable selected source and RDF 1.2's
/// mandatory default datatype map. Keep its snapshot and term-domain identity
/// alongside it. Deserializing this counter is not independent proof validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12SchemaConsistencyReport {
    /// Every examined source appearance, including recursive and repeated terms.
    pub source_occurrences: u64,
    /// Every fully inspected literal appearance, including repeated/nested terms.
    pub literal_occurrences: u64,
    /// Aggregate lexical UTF-8 bytes inspected through successful payload EOF.
    pub lexical_bytes: u64,
}

/// Consistency observations within the checked ordinary-schema source grammar.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12SchemaConsistencyOutcome<T> {
    /// The completely admitted source has an RDFS interpretation under the default map.
    Consistent(Rdfs12SchemaConsistencyReport),
    /// This model theorem does not cover the source; no consistency verdict follows.
    Unsupported {
        /// Exact condition outside the proven source grammar.
        restriction: Rdfs12FragmentRestriction,
        /// Original selected root, term, role and recursive occurrence path.
        occurrence: TermOccurrence<T>,
    },
    /// One recognized ill-typed literal prevents an interpretation of the source.
    /// The entire admitted source and every inspected payload reached successful EOF.
    Inconsistent {
        /// Complete admission and lexical inspection counters.
        report: Rdfs12SchemaConsistencyReport,
        /// First lexical witness from the selected immutable source.
        diagnostic: Rdf12SourceDiagnostic<T>,
    },
}

/// Completed ordinary-schema closure and consistent target-projection work.
///
/// Keep the selected source/target snapshot identities with this observation.
/// A serialized report is not an independently trusted proof certificate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12SchemaReport {
    /// Fully examined original source appearances, including nested terms.
    pub source_occurrences: u64,
    /// Fully examined original target appearances, including nested terms.
    pub target_occurrences: u64,
    /// Work proving that scratch initially equals the selected source exactly.
    pub initial_state_steps: u64,
    /// Completed fourteen-clause RDF/RDFS structural rule fixpoint.
    pub structural: RunReport,
    /// Matching work, including the initial-state work as a cumulative prefix.
    pub matching: EntailmentReport,
    /// Cumulative initial-state, matching and checked schema-target work.
    pub search_steps: u64,
    /// Resources denoting literal values, and the value cases checked for them.
    pub values: Rdfs12ValueReport,
}

/// Completed counters for resources denoting literal values.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12ValueReport {
    /// Novel entailed datatype typings of the source closure.
    pub inferred: u64,
    /// Resources given a distinct value of their minimal region.
    pub free: u64,
    /// Resources of the source closure whose value was chosen by cases.
    pub constrained: u64,
    /// Value cases closed separately, including contradictory ones.
    pub cases: u64,
}

/// A relation whose extension contains exactly its axioms and admitted declarations.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Rdfs12SchemaRelation {
    /// `rdfs:domain`; valid class inclusions do not add declaration pairs.
    Domain,
    /// `rdfs:range`; valid class inclusions do not add declaration pairs.
    Range,
}

/// Observed countermodel condition, scoped to fully admitted immutable inputs.
/// Deserialization does not validate a proof or the input snapshot identities.
/// A model found by value cases reports a term it equates with another one as
/// the representative of both.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12SchemaRefutation<T> {
    /// No consistent substitution matches the closed ordinary-predicate projection.
    OrdinaryProjection,
    /// The ordinary projection matches, but not together with the target's
    /// typings into `rdfs:Literal` and datatype classes: some model gives a
    /// typed term no value of its datatypes.
    DatatypeProjection,
    /// One ground ordinary-name domain/range declaration is false in the model.
    /// Its exact pair is absent from the entire original asserted source.
    AbsentDeclaration {
        /// Exact reserved relation, never inferred from a namespace prefix.
        relation: Rdfs12SchemaRelation,
        /// Original target root-predicate occurrence, including the complete root.
        occurrence: TermOccurrence<T>,
    },
    /// The model interprets every canonical numbered membership relation as empty.
    /// Source admission excludes asserted numbered predicates and reserved schema
    /// paths into them, so a root target pair is false for every blank assignment.
    EmptyContainerProperty {
        /// Original target root-predicate appearance of the checked canonical `rdf:_n`.
        occurrence: TermOccurrence<T>,
    },
    /// No asserted subclass path connects two distinct ordinary named endpoints.
    /// The exact pair is absent from the completed structural closure, which
    /// contains every such path. Identity and reserved-vocabulary paths cannot
    /// supply this off-diagonal pair in the admitted source model.
    AbsentSubclassPath {
        /// Original target root-predicate occurrence, including both named endpoints.
        occurrence: TermOccurrence<T>,
    },
    /// No asserted subproperty path connects two distinct ordinary named endpoints.
    /// The model's subproperty relation is the reflexive/transitive completion of
    /// asserted ordinary edges and standard pairs; reserved paths cannot reach an
    /// ordinary endpoint, so the off-diagonal pair absent from the closure is false.
    AbsentSubpropertyPath {
        /// Original target root-predicate occurrence, including both named endpoints.
        occurrence: TermOccurrence<T>,
    },
}

/// An RDFS decision restricted to the admitted ordinary-schema source grammar.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12SchemaOutcome<T> {
    /// The completed structural closure contains a consistent instance of the target.
    Entailed(Rdfs12SchemaReport),
    /// The checked ordinary-schema model falsifies the target.
    /// This is not failed positive search within an incomplete rule schedule.
    NotEntailed {
        /// Completed admission, closure and bounded search work.
        report: Rdfs12SchemaReport,
        /// Exact condition used to falsify the target in the source model.
        refutation: Rdfs12SchemaRefutation<T>,
    },
    /// No selected D-interpretation satisfies the source: a resource is typed
    /// by datatypes sharing no value, a datatype IRI is typed by a datatype, or
    /// every value case ends in such a typing.
    Inconsistent {
        /// The offending closure typing, of the first case when there are cases.
        occurrence: TermOccurrence<T>,
    },
    /// Admission failed or a matched projection leaves standard constraints unresolved.
    Unsupported {
        /// Exact condition outside the proven decision fragment.
        restriction: Rdfs12FragmentRestriction,
        /// Original source/target root, term, role and recursive occurrence path.
        occurrence: TermOccurrence<T>,
    },
}

/// Source-only consistency for the explicit mandatory-plus-selected numeric map.
/// Keep the map, immutable snapshot, term domain and implementation identity with
/// this observation; deserializing it does not independently validate a model.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12NumericConsistencyOutcome<T> {
    /// The completely admitted source has the specified numeric standard completion.
    Consistent {
        /// Complete source traversal and literal-read counters.
        report: Rdfs12SchemaConsistencyReport,
        /// Native inspection work charged to the fragment search budget.
        value_steps: u64,
    },
    /// This source is outside the proven grammar; no consistency verdict follows.
    Unsupported {
        /// First unsupported source condition.
        restriction: Rdfs12FragmentRestriction,
        /// Original selected appearance.
        occurrence: TermOccurrence<T>,
    },
    /// One completely read selected/default literal has no prescribed value.
    Inconsistent {
        /// Complete source traversal and literal-read counters.
        report: Rdfs12SchemaConsistencyReport,
        /// Native inspection work charged to the fragment search budget.
        value_steps: u64,
        /// First lexical witness, retained only after successful source EOF.
        diagnostic: crate::reasoning::NumericLiteralDiagnostic<T>,
    },
}
