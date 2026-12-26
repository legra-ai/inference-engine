use super::pattern::PatternError;
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::{error::Error, fmt};

/// How a shape is called in a message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeName {
    id: Term,
    /// The property of a shape without an IRI, which says more than a blank node.
    path: Option<Iri<String>>,
}
impl ShapeName {
    pub(super) const fn new(id: Term, path: Option<Iri<String>>) -> Self {
        Self { id, path }
    }
    /// The node of the shapes graph.
    #[must_use]
    pub const fn id(&self) -> &Term {
        &self.id
    }
}
impl fmt::Display for ShapeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.id, &self.path) {
            (Term::Iri(iri), _) => write!(f, "shape <{iri}>"),
            (_, Some(path)) => write!(f, "a shape for the property <{path}>"),
            (Term::BlankNode(node), None) => write!(f, "shape _:{}", node.label()),
            _ => f.write_str("a shape"),
        }
    }
}

/// How a value breaks the rules of SHACL.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IllFormed {
    /// It can have only one value.
    SeveralValues,
    /// Its value is no IRI.
    NoIri,
    /// Its value is no literal.
    NoLiteral,
    /// Its value is a literal, where a shape has to be.
    NoShape,
    /// Its value is no valid literal of this datatype.
    NotA(&'static str),
    /// Its value is no list, or a list that is not complete or without an end.
    NoList,
    /// Its value is none of the node kinds.
    NoNodeKind,
    /// Only a property shape can have it.
    OnlyForProperties,
    /// The shape is a node shape and has a path.
    PathOfNodeShape,
    /// The shape has to have a path and has none.
    NoPath,
    /// The shape is a class as well, and so needs an IRI.
    ClassWithoutIri,
    /// The shape is a literal or a triple term.
    NoNode,
    /// SHACL does not have it. It may be misspelled.
    UnknownTerm,
    /// It has no effect without `sh:pattern`.
    FlagsAlone,
}
impl fmt::Display for IllFormed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SeveralValues => "can have only one value",
            Self::NoIri => "needs an IRI",
            Self::NoLiteral => "needs a literal",
            Self::NoShape => "needs a shape",
            Self::NotA(datatype) => return write!(f, "needs a valid {datatype}"),
            Self::NoList => "needs a complete list",
            Self::NoNodeKind => "needs a node kind such as sh:IRI",
            Self::OnlyForProperties => "needs a shape with sh:path",
            Self::PathOfNodeShape => "cannot be used for a sh:NodeShape",
            Self::NoPath => "is missing",
            Self::ClassWithoutIri => "needs an IRI, as the shape is a class",
            Self::NoNode => "needs an IRI or a blank node",
            Self::UnknownTerm => "is no term of SHACL",
            Self::FlagsAlone => "has no effect without sh:pattern",
        })
    }
}

/// Why shapes cannot be used.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShapeProblem {
    /// The shapes graph breaks a rule of SHACL.
    IllFormed(IllFormed),
    /// This version does not have the construct yet.
    Unsupported,
    /// The pattern cannot be used.
    Pattern(PatternError),
    /// The shape refers to itself, directly or through others.
    Recursive,
}

/// A shape that cannot be used, and why.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeError(Box<Details>);

#[derive(Clone, Debug, Eq, PartialEq)]
struct Details {
    shape: ShapeName,
    /// The property that it is about.
    property: Iri<String>,
    problem: ShapeProblem,
}
impl ShapeError {
    pub(super) fn new(shape: ShapeName, property: Iri<String>, problem: ShapeProblem) -> Self {
        Self(Box::new(Details {
            shape,
            property,
            problem,
        }))
    }
    /// The same error, with another name for the node of the shape.
    #[cfg(feature = "engine")]
    pub(crate) fn renamed<E>(mut self, name: impl Fn(Term) -> Result<Term, E>) -> Result<Self, E> {
        self.0.shape.id = name(self.0.shape.id)?;
        Ok(self)
    }
    /// Which shape it is.
    #[must_use]
    pub fn shape(&self) -> &ShapeName {
        &self.0.shape
    }
    /// Which of its properties has the problem.
    #[must_use]
    pub fn property(&self) -> &Iri<String> {
        &self.0.property
    }
    /// What the problem is.
    #[must_use]
    pub fn problem(&self) -> &ShapeProblem {
        &self.0.problem
    }
}
impl fmt::Display for ShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.0.shape)?;
        match super::vocabulary::local(self.0.property.as_str()) {
            Some(name) => write!(f, "sh:{name}")?,
            None => write!(f, "<{}>", self.0.property)?,
        }
        match &self.0.problem {
            ShapeProblem::IllFormed(reason) => write!(f, " {reason}"),
            ShapeProblem::Unsupported => f.write_str(" is not supported yet"),
            ShapeProblem::Pattern(error) => write!(f, ": {error}"),
            ShapeProblem::Recursive => {
                f.write_str(" leads back to the shape itself, for which SHACL defines no result")
            }
        }
    }
}
impl Error for ShapeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.0.problem {
            ShapeProblem::Pattern(error) => Some(error),
            _ => None,
        }
    }
}
