use super::MessageTemplate;
use crate::shacl::{
    Shape, ShapeError, ShapeName, ShapeProblem, Shapes,
    error::{Hint, Role},
    rules::{CalculatedList, CalculatedNodes},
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
    /// A node expression, once for each value node. Anything but one `true` is a result.
    Expression,
    /// A node expression, once for each different value node, which is its focus node. It gives the
    /// shapes that the value has to conform to.
    NodeShapes,
}
impl QueryKind {
    /// The property of the shape that has the expression, if it is one.
    pub const fn of_expression(self) -> Option<&'static str> {
        match self {
            Self::Expression => Some(v::EXPRESSION),
            Self::NodeShapes => Some(v::NODE_BY_EXPRESSION),
            Self::Solutions | Self::Values => None,
        }
    }
}
/// What runs to check a constraint.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum QueryBody {
    Solutions(Query),
    Values(Query),
    Expression(CalculatedList),
    NodeShapes(CalculatedNodes),
}
impl QueryBody {
    pub const fn kind(&self) -> QueryKind {
        match self {
            Self::Solutions(_) => QueryKind::Solutions,
            Self::Values(_) => QueryKind::Values,
            Self::Expression(_) => QueryKind::Expression,
            Self::NodeShapes(_) => QueryKind::NodeShapes,
        }
    }
    // bounded: by the shapes graph.
    pub fn queries(&self) -> Vec<&Query> {
        match self {
            Self::Solutions(query) | Self::Values(query) => vec![query],
            Self::Expression(list) => list.queries().collect(),
            Self::NodeShapes(nodes) => nodes.queries().collect(),
        }
    }
}
/// A constraint of a shape that is a query, or an expression that is some queries.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QueryConstraint {
    /// `sh:SPARQLConstraintComponent`, one of the components for expressions, or one that the shapes graph declares.
    pub component: Iri<String>,
    /// The value of `sh:sparql`, `sh:expression` or `sh:nodeByExpression`.
    pub source: Option<Term>,
    pub body: QueryBody,
    /// What the query starts with. The columns are the focus node and, unless it is a
    /// `SELECT`, the value node.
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
        if let Some(property) = self.body.kind().of_expression() {
            return ShapeError::of_shape(shape, property, problem);
        }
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
                let validator = match (self.body.kind(), shape.path()) {
                    (QueryKind::Solutions, Some(_)) => v::PROPERTY_VALIDATOR,
                    (QueryKind::Solutions, None) => v::NODE_VALIDATOR,
                    _ => v::VALIDATOR,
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
    /// An expression has a variable that has no value there, and gives nothing.
    NoVariable(String),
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
            IgnoredReason::NoVariable(name) => {
                return format!(
                    "The variable \"{name}\" in a value of <{component}> for {shape} gives nothing, as \
                     no variable has this name here."
                );
            }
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
            IgnoredReason::NoValidator | IgnoredReason::NoTarget | IgnoredReason::NoVariable(_) => {
                None
            }
        }
    }
}
