use crate::sparql_syntax::{AggregateCall, Expression, Position, TriplePattern, Variable};

/// Which triples a pattern matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MatchedGraph {
    /// The base graph, the `DATA` blocks and what rules inferred.
    Everything,
    /// Only the base graph: `GROUND`.
    Base,
}

/// One part of a rule body. The order matters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleElement {
    /// Where it stands in the text.
    pub position: Position,
    /// What it is.
    pub element: Element,
}

/// The kinds of parts of a rule body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Element {
    /// A triple pattern. Its blank nodes behave like variables.
    Triple(TriplePattern),
    /// `FILTER`: keeps the solutions for which it is true.
    Filter(Expression),
    /// `NOT`: keeps the solutions for which its body has no match.
    Not(Negation),
    /// `SET`: gives a variable a new value.
    Set(Assignment),
    /// `GROUP`: aggregates the matches of its own pattern.
    Group(Group),
}

/// `NOT { ... }`
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Negation {
    /// What its patterns match.
    pub graph: MatchedGraph,
    /// Triple patterns and filters.
    // bounded: `RuleLimits::body_elements` for the whole rule.
    pub body: Vec<RuleElement>,
}

/// `SET(?variable := expression)`
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assignment {
    /// The variable that gets a value.
    pub variable: Variable,
    /// The value.
    pub expression: Expression,
}

/// `GROUP BY ?key ... { ... } [ ?variable := COUNT(*) , ... ]`
#[derive(Clone, Debug, Eq, PartialEq)]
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

/// `?variable := COUNT(*)` in a group.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AggregateAssignment {
    /// Where it stands in the text.
    pub position: Position,
    /// The variable that gets the result.
    pub variable: Variable,
    /// What is calculated.
    pub call: AggregateCall,
}
