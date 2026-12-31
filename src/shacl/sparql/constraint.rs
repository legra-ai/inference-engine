use super::MessageTemplate;
use crate::shacl::{
    Shape, ShapeError, ShapeName, ShapeProblem, Shapes, Undescribed,
    error::Hint,
    role::Role,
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
    /// This part of an expression has no value there, and gives nothing.
    NoValue(String),
    /// It has a body, but nothing says that it is a function.
    NoFunction,
    /// SHACL has the function itself.
    StandardFunction,
    /// Nothing can call the function, for this reason.
    UnusableFunction(String),
    /// SHACL has the term for other things than shapes.
    NoMeaning,
    /// SHACL does not have the term, and the node is no shape.
    Unknown,
    /// This version does not support the term, and nothing uses the shape.
    NotUsed,
    /// This version does not support the term, and the results are the same without what it adds
    /// to them.
    NotSupported,
    /// The property refers to a shape about which nothing is stated.
    Undescribed {
        undescribed: Undescribed,
        /// Whether no node can be checked without it. Otherwise it is a shape without constraints.
        is_needed: bool,
    },
}
/// A constraint component that a shape seems to use, or a property of a node of the shapes graph,
/// without an effect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Ignored {
    pub shape: Term,
    pub component: Iri<String>,
    pub reason: IgnoredReason,
}
impl Ignored {
    /// A term of a node that has no effect.
    pub fn term(node: &Term, term: &Iri<String>, reason: IgnoredReason) -> Self {
        Self {
            shape: node.clone(),
            component: term.clone(),
            reason,
        }
    }
    /// What it means for the shape.
    pub fn message(&self) -> String {
        let component = &self.component;
        let node = match &self.shape {
            Term::Iri(iri) => format!("<{iri}>"),
            _ => "a node without a name".to_owned(),
        };
        let shape = self.shape();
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
            IgnoredReason::NoValue(part) => {
                return format!(
                    "In a value of <{component}> for {node}, {part} gives nothing, as it has no value there."
                );
            }
            IgnoredReason::NoFunction => {
                return format!(
                    "The property <{component}> of {node} has no effect. A function has a name, and is a \
                     sh:ListParameterExpressionFunction or a sh:NamedParameterExpressionFunction."
                );
            }
            IgnoredReason::StandardFunction => {
                return format!(
                    "The property <{component}> of {node} has no effect, as SHACL has this function \
                     itself, and it keeps its meaning."
                );
            }
            IgnoredReason::UnusableFunction(problem) => {
                return format!(
                    "No expression can call the function {node}. This has no effect as long as none does. \
                     The reason is: {problem}."
                );
            }
            IgnoredReason::NoTarget => {
                return format!(
                    "A value of <{component}> gives no target nodes for {shape}, as it is a blank \
                     node about which nothing is stated."
                );
            }
            IgnoredReason::NoMeaning => {
                return format!(
                    "The property <{component}> has no effect for {shape}, as SHACL has it for \
                     other things than shapes."
                );
            }
            IgnoredReason::Unknown => {
                return format!(
                    "The property <{component}> of {node} has no effect, as it is no term of \
                     SHACL. It may be misspelled."
                );
            }
            IgnoredReason::NotUsed => {
                return format!(
                    "The property <{component}> of {shape} is not supported yet. The check goes on, \
                     as the shape has no target and no shape that is checked refers to it."
                );
            }
            IgnoredReason::NotSupported => {
                return format!(
                    "The property <{component}> of {node} has no effect, as it is not supported \
                     yet. The results do not have what it would add to them."
                );
            }
            IgnoredReason::Undescribed {
                undescribed,
                is_needed,
            } => {
                let effect = match component.as_str() {
                    _ if *is_needed => "The check fails if a node needs it.",
                    v::TARGET_WHERE => {
                        "Every node conforms to it, as it has no constraints, so this shape is for \
                         all nodes of the data."
                    }
                    v::CONDITION => {
                        "Every node conforms to it, as it has no constraints, so this condition \
                         leaves out no node."
                    }
                    _ => "Every node conforms to it, as it has no constraints.",
                };
                return format!(
                    "The property <{component}> of {node} names the shape <{}>, about which the \
                     shapes graph says nothing. {effect} {}",
                    undescribed.shape,
                    undescribed.reason()
                );
            }
        };
        format!("The constraint component <{component}> has no effect for {shape}, as {why}.")
    }
    /// What to tell people, who can read all of it in the report. An ontology can have hundreds of
    /// shapes that nothing uses, so they are one line.
    #[cfg_attr(not(feature = "cli"), allow(dead_code))]
    pub fn summary(all: &[Self]) -> Vec<String> {
        const NAMED: usize = 3;
        let is_unused = |ignored: &&Self| ignored.reason == IgnoredReason::NotUsed;
        let mut lines = Vec::new();
        let mut others = all.iter().filter(|ignored| !is_unused(ignored));
        if let Some(first) = others.next() {
            let count = match others.count() {
                0 => String::new(),
                more => format!(" There are {} such cases.", more + 1),
            };
            lines.push(format!("{}{count}", first.message()));
        }
        let unused = || all.iter().filter(is_unused);
        match unused().count() {
            0 => {}
            1 => lines.extend(unused().map(Self::message)),
            count => {
                let names = unused().take(NAMED);
                let names = names.map(|one| format!("{} (<{}>)", one.shape(), one.component));
                let names = names.collect::<Vec<_>>().join(", ");
                let more = match count.saturating_sub(NAMED) {
                    0 => String::new(),
                    more => format!(", and {more} more"),
                };
                lines.push(format!(
                    "{count} shapes that nothing uses have a property that is not supported yet: \
                     {names}{more}. The report names all of them."
                ));
            }
        }
        lines
    }
    fn shape(&self) -> String {
        match &self.shape {
            Term::Iri(iri) => format!("shape <{iri}>"),
            _ => "a shape without a name".to_owned(),
        }
    }
    /// Whether it is about a property, and not about a component that has several.
    pub const fn is_property(&self) -> bool {
        matches!(
            self.reason,
            IgnoredReason::NoMeaning
                | IgnoredReason::NoFunction
                | IgnoredReason::StandardFunction
                | IgnoredReason::UnusableFunction(_)
                | IgnoredReason::Unknown
                | IgnoredReason::NotUsed
                | IgnoredReason::NotSupported
                | IgnoredReason::Undescribed { .. }
        )
    }
    /// What the note is about, besides the node and the property.
    pub const fn value(&self) -> Option<&Iri<String>> {
        match &self.reason {
            IgnoredReason::Undescribed { undescribed, .. } => Some(&undescribed.shape),
            _ if self.is_property() => None,
            _ => Some(&self.component),
        }
    }
    /// The property that it is about: the parameter that has no value, or the one that has no
    /// effect.
    pub const fn property(&self) -> Option<&Iri<String>> {
        match &self.reason {
            IgnoredReason::Incomplete(parameter) => Some(parameter),
            IgnoredReason::NoValidator
            | IgnoredReason::NoTarget
            | IgnoredReason::NoVariable(_)
            | IgnoredReason::NoValue(_) => None,
            IgnoredReason::NoMeaning
            | IgnoredReason::NoFunction
            | IgnoredReason::StandardFunction
            | IgnoredReason::UnusableFunction(_)
            | IgnoredReason::Unknown
            | IgnoredReason::NotUsed
            | IgnoredReason::NotSupported
            | IgnoredReason::Undescribed { .. } => Some(&self.component),
        }
    }
}
