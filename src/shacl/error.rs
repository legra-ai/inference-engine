#[cfg(feature = "engine")]
use super::{KnownCheck, Shape};
use super::{evaluation_failure::EvaluationFailure, pattern::PatternError};
use crate::sparql_rl::{CheckError, ConstructError};
#[cfg(feature = "engine")]
use crate::sparql_syntax::query::QueryError;
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
#[cfg(feature = "engine")]
use shacl_structural_model::ShaclPath;
use std::{error::Error, fmt};

/// What a node of the shapes graph is read as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Shape,
    Rule,
    Template,
    RuleSet,
    /// Something that declares prefixes.
    Prefixes,
    /// A value of `sh:sparql`.
    Constraint,
    Component,
    Validator,
}
impl Role {
    const fn word(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Rule => "rule",
            Self::Template => "rule template",
            Self::RuleSet => "rule set",
            Self::Prefixes => "prefixes of",
            Self::Constraint => "SPARQL constraint",
            Self::Component => "constraint component",
            Self::Validator => "validator",
        }
    }
}

/// What tells people which node without an IRI is meant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Hint {
    /// The property of a shape, or of the shape that has it.
    Property(Iri<String>),
    /// The shape that has it.
    Shape(Iri<String>),
    /// The constraint component that has it.
    Component(Iri<String>),
}
impl Hint {
    /// For what belongs to a shape.
    pub fn of_shape(shape: &Term, property: Option<&Iri<String>>) -> Option<Self> {
        match shape {
            Term::Iri(iri) => Some(Self::Shape(iri.clone())),
            _ => property.cloned().map(Self::Property),
        }
    }
}
/// How a shape is called in a message. Rules, and what belongs to them, have such names too.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeName {
    role: Role,
    id: Term,
    /// Says more than a blank node.
    hint: Option<Hint>,
}
impl ShapeName {
    /// The same name with another one for the node.
    #[cfg(feature = "engine")]
    pub(crate) fn renamed<E>(mut self, name: impl Fn(Term) -> Result<Term, E>) -> Result<Self, E> {
        self.id = name(self.id)?;
        Ok(self)
    }
    pub(super) const fn new(role: Role, id: Term, hint: Option<Hint>) -> Self {
        Self { role, id, hint }
    }
    /// The node of the shapes graph.
    #[must_use]
    pub const fn id(&self) -> &Term {
        &self.id
    }
}
impl fmt::Display for ShapeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = self.role.word();
        match (&self.id, &self.hint) {
            (Term::Iri(iri), _) => write!(f, "{word} <{iri}>"),
            (_, Some(Hint::Shape(shape))) => write!(f, "a {word} of shape <{shape}>"),
            (_, Some(Hint::Component(component))) => {
                write!(f, "a {word} of constraint component <{component}>")
            }
            (_, Some(Hint::Property(path))) => match self.role {
                Role::Shape => write!(f, "a shape for the property <{path}>"),
                _ => write!(f, "a {word} of a shape for the property <{path}>"),
            },
            (Term::BlankNode(node), None) => write!(f, "{word} _:{}", node.label()),
            _ => write!(f, "a {word}"),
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
    /// The path of the shape has to be a single property.
    OnlyForPredicates,
    /// The shape is a node shape and has a path.
    PathOfNodeShape,
    /// It has to be there.
    Missing,
    /// The shape is a class as well, and so needs an IRI.
    ClassWithoutIri,
    /// The shape is a literal or a triple term.
    NoNode,
    /// SHACL does not have it. It may be misspelled.
    UnknownTerm,
    /// It has no effect without `sh:pattern`.
    FlagsAlone,
    /// It has no effect without `sh:reifierShape`.
    RequiredAlone,
    /// The path of the shape has to be a property.
    LongPath,
    /// Another declaration has the same name with another meaning.
    Conflict,
    /// The last part of its IRI cannot be the name of a variable, or has a meaning of its own.
    NoParameterName,
    /// It is a template and no subclass of `sh:Rule`.
    NoRuleClass,
    /// The `sh:ruleProcessor` of the rule set decides it.
    UpToProcessor,
    /// Its value is no node expression.
    NoExpression,
    /// The node expression is one that does not have it.
    NoPart,
    /// Its value is no property path.
    NoPath,
    /// The function takes fewer or more arguments.
    Arguments,
    /// The query has another form than `SELECT` or `ASK`, as its property says.
    QueryForm,
    /// The query of a node expression does not select one variable.
    OneVariable,
    /// The query does not select `$this`.
    NoFocusNode,
    /// Nothing uses the shape as a SPARQL constraint.
    NoConstraint,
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
            Self::OnlyForPredicates => "needs a sh:path that is a single property",
            Self::PathOfNodeShape => "cannot be used for a sh:NodeShape",
            Self::Missing => "is missing",
            Self::ClassWithoutIri => "needs an IRI, as the shape is a class",
            Self::NoNode => "needs an IRI or a blank node",
            Self::UnknownTerm => "is no term of SHACL",
            Self::FlagsAlone => "has no effect without sh:pattern",
            Self::RequiredAlone => "has no effect without sh:reifierShape",
            Self::LongPath => "needs a shape whose sh:path is a single property",
            Self::Conflict => "has the same name as another one, with another meaning",
            Self::NoParameterName => "cannot be the name of a parameter",
            Self::NoRuleClass => "has to say that a rule template is a subclass of sh:Rule",
            Self::UpToProcessor => {
                "cannot be used here, as the sh:ruleProcessor of the rule set decides it"
            }
            Self::NoExpression => "needs a node expression",
            Self::NoPart => "is no part of the node expression that has it",
            Self::NoPath => "needs a property path",
            Self::Arguments => "has too few or too many arguments",
            Self::QueryForm => "needs a query that starts with SELECT, or with ASK for sh:ask",
            Self::OneVariable => "needs a query that starts with SELECT and names one variable",
            Self::NoFocusNode => "needs a query that selects $this",
            Self::NoConstraint => "has no effect here, as no sh:sparql leads to it",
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
    /// The query of a rule cannot be used.
    Query(Box<ConstructError>),
    /// The query of a constraint cannot be used.
    #[cfg(feature = "engine")]
    Constraint(Box<QueryError>),
    /// A part of the query of a constraint is not supported yet. This says which.
    #[cfg(feature = "engine")]
    UnsupportedQuery(String),
    /// A solution of the query says that the constraint fails for this node.
    #[cfg(feature = "engine")]
    FailsFor(String),
    /// A part of the node expression, known by this property, fails for this node.
    #[cfg(feature = "engine")]
    ExpressionFails {
        /// The property of the part.
        part: Iri<String>,
        /// Why it fails.
        failure: EvaluationFailure,
        /// In N-Triples syntax.
        node: String,
    },
    /// No type of the rule is one that this version runs.
    RuleType,
    /// This version does not know the processor.
    Processor,
    /// Some rules have a processor and others do not, which this version cannot run together.
    ProcessorOfSome,
    /// The processor of a rule set only takes rules in SPARQL.
    ProcessorOfSparql,
    /// A node expression that a rule needs always fails.
    Failure(EvaluationFailure),
    /// A node expression is a blank node without a statement that this version knows, or a
    /// condition is a node without any.
    NothingKnown,
    /// It is nested too deep, or too large, or contains itself.
    TooLarge,
    /// The processor of a rule set refuses its rules.
    RuleSet(Box<CheckError>),
    /// There are more rules than this.
    TooManyRules(usize),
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
        self.0.shape = self.0.shape.renamed(name)?;
        Ok(self)
    }
    /// A node expression that is known by this property has failed.
    #[cfg(feature = "engine")]
    pub(crate) fn of_check(check: &KnownCheck) -> Self {
        let property = Iri::<String>::known(check.property);
        let problem = ShapeProblem::Failure(check.failure);
        Self::new(check.shape.clone(), property, problem)
    }
    /// A node expression that is the value of a property of a shape fails for a node.
    #[cfg(feature = "engine")]
    pub(crate) fn of_expression(
        shape: &Shape,
        property: &'static str,
        part: &'static str,
        failure: EvaluationFailure,
        node: String,
    ) -> Self {
        let problem = ShapeProblem::ExpressionFails {
            part: Iri::<String>::known(part),
            failure,
            node,
        };
        Self::of_shape(shape, property, problem)
    }
    /// A problem with a property of a shape.
    #[cfg(feature = "engine")]
    pub(super) fn of_shape(shape: &Shape, property: &'static str, problem: ShapeProblem) -> Self {
        let hint = match shape.path() {
            Some(ShaclPath::Predicate(path)) => Some(Hint::Property(path.clone())),
            _ => None,
        };
        let name = ShapeName::new(Role::Shape, shape.id().clone(), hint);
        Self::new(name, Iri::<String>::known(property), problem)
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
            ShapeProblem::Query(error) => write!(f, ": {error}"),
            #[cfg(feature = "engine")]
            ShapeProblem::Constraint(error) => write!(f, ": {error}"),
            #[cfg(feature = "engine")]
            ShapeProblem::UnsupportedQuery(reason) => write!(f, ": {reason}"),
            #[cfg(feature = "engine")]
            ShapeProblem::FailsFor(node) => {
                write!(f, " says with ?failure that it fails for {node}")
            }
            #[cfg(feature = "engine")]
            ShapeProblem::ExpressionFails {
                part,
                failure,
                node,
            } => write!(f, " fails for {node}: <{part}>: {failure}"),
            ShapeProblem::RuleType => f.write_str(
                " has none of the types that can run, which are sh:SPARQLRule, sh:TripleRule and \
                 the instances of sh:SPARQLRuleTemplate",
            ),
            ShapeProblem::Processor => f.write_str(
                " is none that this version knows, which are \"SRL\" and \"SRL 1.2\" at a rule set",
            ),
            ShapeProblem::ProcessorOfSome => {
                f.write_str(" is not supported yet together with rules outside of the rule set")
            }
            ShapeProblem::ProcessorOfSparql => {
                f.write_str(" is only for rules in SPARQL, and the rule set has a sh:TripleRule")
            }
            ShapeProblem::Failure(failure) => write!(f, " fails: {failure}"),
            ShapeProblem::NothingKnown => {
                f.write_str(" has a node about which nothing is known, such as []")
            }
            ShapeProblem::TooLarge => f.write_str(
                " is nested deeper or larger than this version allows, or contains itself",
            ),
            ShapeProblem::RuleSet(error) => write!(f, ": {error}"),
            ShapeProblem::TooManyRules(limit) => {
                write!(f, " makes more than {limit} rules together with the others")
            }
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
            ShapeProblem::Query(error) => Some(error.as_ref()),
            #[cfg(feature = "engine")]
            ShapeProblem::Constraint(error) => Some(error.as_ref()),
            ShapeProblem::RuleSet(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
