use super::MessageTemplate;
use crate::shacl::{
    Shape, ShapeError, ShapeName, ShapeProblem, Shapes,
    error::{Hint, Role},
    vocabulary as v,
};
use crate::sparql_syntax::query::{Prebound, Query};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{Severity, ShaclPath};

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
    /// The expressions of which each can say that it is out of use for a focus node.
    // bounded: one of the constraint, and one of the statement that has it.
    pub switches: Vec<Term>,
}
impl QueryConstraint {
    /// A problem with the query for a shape.
    pub fn error(&self, shape: &Shape, problem: ShapeProblem) -> ShapeError {
        let (name, property) = match &self.source {
            Some(source) => {
                let property = match shape.path() {
                    Some(ShaclPath::Predicate(property)) => Some(property),
                    _ => None,
                };
                let hint = Hint::of_shape(shape.id(), property);
                let name = ShapeName::new(Role::Constraint, source.clone(), hint);
                (name, v::SELECT)
            }
            None => {
                let component = Term::Iri(self.component.clone());
                let validator = match (self.kind, shape.path()) {
                    (QueryKind::Values, _) => v::VALIDATOR,
                    (QueryKind::Solutions, Some(_)) => v::PROPERTY_VALIDATOR,
                    (QueryKind::Solutions, None) => v::NODE_VALIDATOR,
                };
                (ShapeName::new(Role::Component, component, None), validator)
            }
        };
        let property = Iri::parse_owned(property.to_owned());
        let property = property.expect("the vocabulary has only IRIs");
        ShapeError::new(name, property, problem)
    }
}
impl ShapeError {
    /// A query says that a constraint of a shape has no result for a node.
    pub(crate) fn of_query(shapes: &Shapes, shape: usize, place: usize, node: String) -> Self {
        let shape = &shapes.shapes[shape];
        let query = shape.query_at(place).expect("only a query fails");
        query.error(shape, ShapeProblem::FailsFor(node))
    }
}
/// Why a use of a constraint component has no effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum IgnoredReason {
    /// The shape has no value for this parameter, which is not optional.
    Incomplete(Iri<String>),
    /// The component has no query for shapes of this kind.
    NoValidator,
    /// An expression for target nodes is a node without statements, and gives nothing.
    NoTarget,
}
/// A constraint component that a shape seems to use, or a property of the shape, without an effect.
/// SHACL wants it to be ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Ignored {
    pub shape: Term,
    pub component: Iri<String>,
    pub reason: IgnoredReason,
}
impl Ignored {
    /// What it means for the shape.
    pub fn message(&self) -> String {
        let shape = match &self.shape {
            Term::Iri(iri) => format!("shape <{iri}>"),
            _ => "a shape without a name".to_owned(),
        };
        let component = &self.component;
        let why = match &self.reason {
            IgnoredReason::Incomplete(parameter) => {
                format!("there is no value for its parameter <{parameter}>")
            }
            IgnoredReason::NoValidator => "it has no validator for this kind of shape".to_owned(),
            IgnoredReason::NoTarget => {
                return format!(
                    "A value of <{component}> gives no target nodes for {shape}, as it is a blank \
                     node about which nothing is stated."
                );
            }
        };
        format!("The constraint component <{component}> has no effect for {shape}, as {why}.")
    }
    /// The parameter that has no value.
    pub const fn missing(&self) -> Option<&Iri<String>> {
        match &self.reason {
            IgnoredReason::Incomplete(parameter) => Some(parameter),
            IgnoredReason::NoValidator | IgnoredReason::NoTarget => None,
        }
    }
}
