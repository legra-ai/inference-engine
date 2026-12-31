use crate::sparql_syntax::{
    AggregateCall, AggregateFunction, Expression, PathPattern, Position, PredicatePattern,
    TermPattern, TriplePattern, Variable,
};
use iri_rfc3987::Iri;

/// Which triples a pattern matches.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MatchedGraph {
    /// The base graph, the `DATA` blocks and what rules inferred.
    Everything,
    /// Only the base graph: `GROUND`.
    Base,
}

/// One part of a rule body. The order matters.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct RuleElement {
    /// Where it stands in the text.
    pub position: Position,
    /// What it is.
    pub element: Element,
}

/// The kinds of parts of a rule body.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Element {
    /// A triple pattern. Its blank nodes behave like variables.
    Triple(TriplePattern),
    /// A property path with `*`, `+` or `?` around it, or one with `!` whose solutions are counted.
    /// Only queries have it.
    Path(RepeatedPath),
    /// `FILTER`: keeps the solutions for which it is true.
    Filter(Expression),
    /// `NOT`: keeps the solutions for which its body has no match.
    Not(Negation),
    /// `SET`: gives a variable a new value.
    Set(Assignment),
    /// `GROUP`: aggregates the matches of its own pattern.
    Group(Group),
    /// One value for all nodes that some patterns give. No text has it.
    Combined(Combined),
    /// The nodes that a rule of a SHACL shape is for. No text has it.
    Target(Target),
    /// The node of such a rule conforms to some shapes. No text has it either.
    Conforming(Conforming),
    /// The triples that a query makes, for such a rule that no other elements can say. No text
    /// has it either.
    Constructed(Constructed),
}

/// A path that is no sequence of triple patterns.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct RepeatedPath {
    /// The path between two terms.
    pub pattern: PathPattern,
    /// From where it leads without a step.
    pub start: PathStart,
}
impl RepeatedPath {
    pub(crate) const fn new(pattern: PathPattern, start: PathStart) -> Self {
        Self { pattern, start }
    }
    /// A path as a query has it, before anything has a value from outside.
    pub(crate) fn of_query(pattern: PathPattern) -> Self {
        let is_term =
            |end: &TermPattern| matches!(end, TermPattern::Iri(_) | TermPattern::Literal(_));
        let start = match pattern.ends().into_iter().any(is_term) {
            true => PathStart::Named,
            false => PathStart::Node,
        };
        Self::new(pattern, start)
    }
    /// Whether its solutions depend on which terms are nodes of the graph.
    pub(crate) fn needs_nodes(&self) -> bool {
        let path = &self.pattern.path;
        match self.start {
            PathStart::Known => false,
            PathStart::Named => path.can_be_empty() && !path.names_itself(),
            PathStart::Node | PathStart::Value => path.can_be_empty(),
        }
    }
}
/// What leads to itself if a path has no steps.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PathStart {
    /// Between two variables of a query, only the nodes of the graph. It does not matter whether
    /// one has a value already, such as `$this`.
    Node,
    /// The same, and the rest of the rule shows that both ends are such nodes.
    Known,
    /// The query names an end, which leads to itself even if no statement has it.
    Named,
    /// Whatever value it has, as in the node expressions of SHACL.
    Value,
}

/// A pattern that matches everything, whatever graph the rule reads.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Target {
    /// It gives `$this` a value.
    pub pattern: TriplePattern,
    /// The class that the object of the pattern is, or that is above it.
    pub class: Option<Iri<String>>,
}

/// The `sh:condition` of a rule. The executor finds the nodes for which it holds.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Conforming {
    /// The node that the rule is for.
    pub node: TermPattern,
    /// The number of the condition among those of the rules that run.
    pub condition: usize,
}

/// The triples that a `CONSTRUCT` makes from one triple of its template. The executor evaluates
/// the query.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Constructed {
    /// The number of the query among those of the rules that run.
    pub query: usize,
    /// The place of the triple in the template.
    pub triple: usize,
    /// The variables that get the subject, predicate and object. `None` for a term that the
    /// template names itself.
    pub variables: [Option<Variable>; 3],
}

impl Target {
    /// Every instance of a class and its subclasses. `way` gets the class of each.
    pub(crate) fn instances(node: Variable, way: Variable, class: Iri<String>) -> Self {
        let rdf_type = Iri::<String>::known("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
        Self {
            pattern: TriplePattern {
                subject: TermPattern::Variable(node),
                predicate: PredicatePattern::Iri(rdf_type),
                object: TermPattern::Variable(way),
            },
            class: Some(class),
        }
    }
    /// The variable of the node that a rule is for.
    pub(crate) fn node() -> Variable {
        Variable::new("this".to_owned())
    }
    /// A variable for what makes a node a target. No query can name it.
    pub(crate) fn way() -> Variable {
        Variable::new("target of this".to_owned())
    }
}

/// `NOT { ... }`
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Negation {
    /// What its patterns match.
    pub graph: MatchedGraph,
    /// Triple patterns and filters.
    // bounded: `RuleLimits::body_elements` for the whole rule.
    pub body: Vec<RuleElement>,
}

/// `SET(?variable := expression)`
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Assignment {
    /// The variable that gets a value.
    pub variable: Variable,
    /// The value.
    pub expression: Expression,
}

/// `GROUP BY ?key ... { ... } [ ?variable := COUNT(*) , ... ]`
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Group {
    /// The distinct variables after `BY`. Without any there is always one group.
    // bounded: variables that one rule names.
    pub keys: Vec<Variable>,
    /// Triple patterns, filters and assignments.
    // bounded: `RuleLimits::body_elements` for the whole rule.
    pub pattern: Vec<RuleElement>,
    /// What is calculated for each group.
    // bounded: written out in one rule.
    pub aggregates: Vec<AggregateAssignment>,
}

/// The sum of the nodes that several patterns give, or the smallest or largest one. Each node is
/// there once. Without any, nothing matches.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Combined {
    /// Where it stands in the text.
    pub position: Position,
    /// The variables with a value from outside that the sources read. Each of their values has a
    /// result of its own.
    // bounded: variables that one rule names.
    pub keys: Vec<Variable>,
    /// What gives the nodes.
    // bounded: by the size of one expression.
    pub sources: Vec<Source>,
    /// What is calculated.
    pub function: AggregateFunction,
    /// The variable that gets the result.
    pub variable: Variable,
}

/// A pattern that gives nodes. It can have everything that a rule body can have.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Source {
    /// What has to match.
    // bounded: `RuleLimits::body_elements` for the whole rule.
    pub elements: Vec<RuleElement>,
    /// A constant, or a variable of the pattern or from outside.
    pub node: TermPattern,
}

/// `?variable := COUNT(*)` in a group.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct AggregateAssignment {
    /// Where it stands in the text.
    pub position: Position,
    /// The variable that gets the result.
    pub variable: Variable,
    /// What is calculated.
    pub call: AggregateCall,
}
