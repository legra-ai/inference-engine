use super::MessageTemplate;
use crate::sparql_syntax::query::{Prebound, Query};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::Severity;

/// What a query is asked, and what its answer means.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QueryKind {
    /// `SELECT`, once for each focus node. Each solution is a result.
    Solutions,
    /// `ASK`, once for each value node. `false` is a result.
    Values,
}
/// A constraint of a shape that is a query.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QueryConstraint {
    /// `sh:SPARQLConstraintComponent`, or one that the shapes graph declares.
    pub component: Iri<String>,
    /// The value of `sh:sparql`.
    pub source: Option<Term>,
    pub kind: QueryKind,
    pub query: Query,
    /// What the query starts with. The columns are the focus node and, for `ASK`, the value node.
    pub prebound: Prebound,
    /// In place of the one of the shape.
    pub severity: Option<Severity>,
    /// In place of those of the shape. A solution can have its own.
    // bounded: by the statements of the shapes graph.
    pub messages: Vec<MessageTemplate>,
}
/// Why a use of a constraint component has no effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum IgnoredReason {
    /// The shape has no value for this parameter, which is not optional.
    Incomplete(Iri<String>),
    /// The component has no query for shapes of this kind.
    NoValidator,
}
/// A constraint component that a shape seems to use, without an effect. SHACL wants it to be
/// ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Ignored {
    pub shape: Term,
    pub component: Iri<String>,
    pub reason: IgnoredReason,
}
