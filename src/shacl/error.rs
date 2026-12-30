use super::{EvaluationFailure, UnsupportedCase, ill_formed::IllFormed, pattern::PatternError};
#[cfg(feature = "engine")]
use super::{KnownCheck, PartName, Shape, Undescribed};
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
    /// One that is made of a node expression.
    Function,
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
            Self::Function => "function",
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

/// Why shapes cannot be used.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ShapeProblem {
    /// The shapes graph breaks a rule of SHACL.
    IllFormed(IllFormed),
    /// This version does not have the construct yet.
    Unsupported,
    /// This version has the construct, but not for this case.
    UnsupportedCase(UnsupportedCase),
    /// An expression reads this property, for which a shape calculates values. This version does
    /// not calculate one from the other yet.
    ReadsCalculated(Iri<String>),
    /// The pattern cannot be used.
    Pattern(PatternError),
    /// The shape refers to itself, directly or through others.
    Recursive,
    /// The function calls itself, directly or through others. These are the functions on the way.
    RecursiveFunction(Vec<Iri<String>>),
    /// Two functions have the same key parameter, so nobody knows which one an expression calls.
    SharedKey {
        /// The path of the parameter.
        parameter: Iri<String>,
        /// The other function.
        other: Iri<String>,
    },
    /// The query of a rule cannot be used.
    Query(Box<ConstructError>),
    /// The query of a constraint cannot be used.
    #[cfg(feature = "engine")]
    Constraint(Box<QueryError>),
    /// A part of the query of a constraint is not supported yet. This says which.
    #[cfg(feature = "engine")]
    UnsupportedQuery(String),
    /// The graph says nothing about a shape that it refers to, so this node cannot be checked.
    #[cfg(feature = "engine")]
    Undescribed {
        /// The name of the shape that is missing.
        shape: Iri<String>,
        /// What the graph imports without having it, if the shape can be in there.
        import: Option<Iri<String>>,
        /// The node, in N-Triples syntax.
        node: String,
    },
    /// A solution of the query says that the constraint fails for this node.
    #[cfg(feature = "engine")]
    FailsFor(String),
    /// The expression that says which shapes a node has to conform to gives something else.
    #[cfg(feature = "engine")]
    GivesNoShape {
        /// What it gives, in N-Triples syntax.
        given: String,
        /// The node, in the same syntax.
        node: String,
    },
    /// The node expression fails for this node.
    #[cfg(feature = "engine")]
    ExpressionFails {
        /// The property of the part that fails, if it is not the whole expression.
        part: Option<Iri<String>>,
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
    /// Whether the shape is only read since the condition of a rule can need any.
    can_be_needed: bool,
}
impl ShapeError {
    pub(super) fn new(shape: ShapeName, property: Iri<String>, problem: ShapeProblem) -> Self {
        Self(Box::new(Details {
            shape,
            property,
            problem,
            can_be_needed: false,
        }))
    }
    /// The same error, for a shape that is read since an expression can give any.
    #[cfg(feature = "engine")]
    pub(super) fn can_be_needed(mut self) -> Self {
        self.0.can_be_needed = true;
        self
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
        let property = check.part.iri();
        let problem = ShapeProblem::Failure(check.failure);
        Self::new(check.shape.clone(), property, problem)
    }
    /// A node expression that is the value of a property of a shape fails for a node.
    #[cfg(feature = "engine")]
    pub(crate) fn of_expression(
        shape: &Shape,
        property: &'static str,
        part: &PartName,
        failure: EvaluationFailure,
        node: String,
    ) -> Self {
        let problem = ShapeProblem::ExpressionFails {
            part: (!part.is(property)).then(|| part.iri()),
            failure,
            node,
        };
        Self::of_shape(shape, property, problem)
    }
    /// What says which shapes a node has to conform to gives something else.
    #[cfg(feature = "engine")]
    pub(crate) fn of_given(shape: &Shape, given: String, node: String) -> Self {
        let problem = ShapeProblem::GivesNoShape { given, node };
        Self::of_shape(shape, super::vocabulary::NODE_BY_EXPRESSION, problem)
    }
    /// The shapes graph says nothing about a property shape of a shape.
    #[cfg(feature = "engine")]
    pub(super) fn of_undescribed(shape: &Shape, missing: Undescribed, node: String) -> Self {
        let problem = ShapeProblem::Undescribed {
            shape: missing.shape,
            import: missing.import,
            node,
        };
        Self::of_shape(shape, super::vocabulary::PROPERTY, problem)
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
            ShapeProblem::ReadsCalculated(property) => write!(
                f,
                " cannot read <{property}> yet, as a shape calculates values for it"
            ),
            ShapeProblem::RecursiveFunction(names) => {
                let names: Vec<_> = names.iter().map(|name| format!("<{name}>")).collect();
                write!(f, " leads back to the function: {}", names.join(" calls "))
            }
            ShapeProblem::SharedKey { parameter, other } => write!(
                f,
                " is true for <{parameter}>, which belongs to the function <{other}> as well"
            ),
            ShapeProblem::Unsupported => f.write_str(" is not supported yet"),
            ShapeProblem::UnsupportedCase(case) => write!(f, " is not supported yet {case}"),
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
            } => match part {
                Some(part) => write!(f, " fails for {node}: <{part}>: {failure}"),
                None => write!(f, " fails for {node}: {failure}"),
            },
            #[cfg(feature = "engine")]
            ShapeProblem::GivesNoShape { given, node } => write!(
                f,
                " fails for {node}: it gives {given}, which is not the IRI of a shape"
            ),
            #[cfg(feature = "engine")]
            ShapeProblem::Undescribed {
                shape,
                import,
                node,
            } => write!(
                f,
                " names <{shape}>, about which the shapes graph says nothing, so {node} cannot be \
                 checked. {}",
                Undescribed::reason_for(import.as_ref())
            ),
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
            ShapeProblem::NothingKnown => f.write_str(
                " has a node about which nothing is known, such as [], or a call of a function \
                 without a definition",
            ),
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
        }?;
        if self.0.can_be_needed {
            f.write_str(
                ". The condition of a rule has sh:nodeByExpression, which can give any shape, so \
                 all shapes are read",
            )?;
        }
        Ok(())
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
