use super::{Element, Group, Rule, RuleElement, RuleLabel};
use crate::sparql_syntax::{BlankNode, Expression, Position, Variable};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::{error::Error, fmt};

/// The first thing that makes a rule not well-formed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WellFormednessError {
    /// The rule.
    pub rule: Box<RuleLabel>,
    /// Where the element starts that is wrong, or the rule if it is the head.
    pub position: Position,
    /// What is wrong.
    pub problem: WellFormednessProblem,
}
impl fmt::Display for WellFormednessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: in {}, {}", self.position, self.rule, self.problem)
    }
}
impl Error for WellFormednessError {}

/// What can make a rule not well-formed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub enum WellFormednessProblem {
    /// A pattern uses a name that belongs to another scope: to a `NOT` or `GROUP`
    /// before it, or to the rule outside a `GROUP`.
    OutOfScope(Variable),
    /// A `FILTER` or `SET` reads a variable that has no value there.
    NoValue(Variable),
    /// A `SET` assigns to a variable that is used before.
    Reassigned(Variable),
    /// The pattern of a `GROUP` gives its key no value.
    UnboundGroupKey(Variable),
    /// An aggregate assigns to a variable that is used before.
    ReassignedByAggregate(Variable),
    /// An aggregate reads a variable that has no value in its group.
    NoValueInGroup(Variable),
    /// A blank node occurs in two blocks of triple patterns.
    SplitBlankNode(BlankNode),
    /// The head uses a variable that the body gives no value.
    UnboundInHead(Variable),
}
impl fmt::Display for WellFormednessProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfScope(variable) => write!(
                f,
                "{variable} is already the name of a variable in another scope; use another \
                 name, or make it a key of the GROUP if it has to be the same variable"
            ),
            Self::NoValue(variable) => write!(
                f,
                "{variable} has no value here; a triple pattern, SET or GROUP before this \
                 has to give it one"
            ),
            Self::Reassigned(variable) => write!(
                f,
                "SET cannot change {variable}, which is already in use; use a new variable"
            ),
            Self::UnboundGroupKey(variable) => write!(
                f,
                "the pattern of this GROUP gives its key {variable} no value"
            ),
            Self::ReassignedByAggregate(variable) => write!(
                f,
                "an aggregate cannot change {variable}, which is already in use; use a new \
                 variable"
            ),
            Self::NoValueInGroup(variable) => write!(
                f,
                "the pattern of this GROUP gives {variable} no value to aggregate"
            ),
            Self::SplitBlankNode(node) => write!(
                f,
                "the blank node {node} occurs on both sides of another element; use a variable \
                 or move the triple patterns together"
            ),
            Self::UnboundInHead(variable) => write!(
                f,
                "the head uses {variable}, but the body gives it no value"
            ),
        }
    }
}

type Outcome = Result<(), (Position, WellFormednessProblem)>;

/// The check of one rule. `in_scope` and `in_use` are the sets with these names in
/// the specification, at the current point of a sequence.
#[derive(Default)]
pub(super) struct WellFormedness<'a> {
    /// The number of the block of triple patterns in which each blank node occurs.
    blank_nodes: HashMap<&'a BlankNode, usize>,
    blocks: usize,
}
/// Variables that have a value, and those whose name belongs to another scope. An inner
/// sequence refers to the scope around it, since a copy for each would be expensive.
// bounded: variables that one rule names.
#[derive(Default)]
struct Scope<'a, 'o> {
    in_scope: HashSet<&'a Variable>,
    in_use: HashSet<&'a Variable>,
    outer: Option<Outer<'a, 'o>>,
}
struct Outer<'a, 'o> {
    scope: &'o Scope<'a, 'o>,
    /// For a group, the only variables whose values it sees.
    keys: Option<&'o HashSet<&'a Variable>>,
}

impl<'a> WellFormedness<'a> {
    pub fn check(index: usize, rule: &'a Rule) -> Result<(), WellFormednessError> {
        let error = |(position, problem)| WellFormednessError {
            rule: Box::new(rule.label(index)),
            position,
            problem,
        };
        let mut scope = Scope::default();
        let mut check = Self::default();
        check.sequence(&rule.body, &mut scope).map_err(error)?;
        let mut unbound = None;
        for template in &rule.head {
            template.visit_variables(&mut |variable| {
                if !scope.has_value(variable) {
                    unbound.get_or_insert(variable);
                }
            });
        }
        match unbound {
            None => Ok(()),
            Some(variable) => {
                let problem = WellFormednessProblem::UnboundInHead(variable.clone());
                Err(error((rule.position, problem)))
            }
        }
    }
    /// Note where a blank node is, and whether it was in another block.
    fn blank_node(&mut self, node: &'a BlankNode, problem: &mut Option<WellFormednessProblem>) {
        if *self.blank_nodes.entry(node).or_insert(self.blocks) != self.blocks {
            problem.get_or_insert(WellFormednessProblem::SplitBlankNode(node.clone()));
        }
    }
    fn sequence(&mut self, elements: &'a [RuleElement], scope: &mut Scope<'a, '_>) -> Outcome {
        self.blocks += 1;
        for part in elements {
            let position = part.position;
            let fail = |problem| Err((position, problem));
            match &part.element {
                Element::Triple(pattern) => {
                    let mut problem = None;
                    pattern.visit_variables(&mut |variable| {
                        if scope.is_elsewhere(variable) {
                            problem = Some(WellFormednessProblem::OutOfScope(variable.clone()));
                        }
                        scope.define(variable);
                    });
                    pattern.visit_blank_nodes(&mut |node| self.blank_node(node, &mut problem));
                    if let Some(problem) = problem {
                        return fail(problem);
                    }
                    continue;
                }
                Element::Path(path) => {
                    let mut problem = None;
                    path.pattern.visit_variables(&mut |variable| {
                        if scope.is_elsewhere(variable) {
                            problem = Some(WellFormednessProblem::OutOfScope(variable.clone()));
                        }
                        scope.define(variable);
                    });
                    path.pattern
                        .visit_blank_nodes(&mut |node| self.blank_node(node, &mut problem));
                    if let Some(problem) = problem {
                        return fail(problem);
                    }
                    continue;
                }
                Element::Target(target) => {
                    let mut define = |variable| scope.define(variable);
                    target.pattern.visit_variables(&mut define);
                }
                // Its variable is the one of the target.
                Element::Conforming(_) => {}
                Element::Constructed(constructed) => {
                    let variables = constructed.variables.iter().flatten();
                    variables.for_each(|variable| scope.define(variable));
                }
                Element::Filter(condition) => scope.check_values(position, condition)?,
                Element::Set(set) => {
                    scope.check_values(position, &set.expression)?;
                    if scope.is_known(&set.variable) {
                        let variable = set.variable.clone();
                        return fail(WellFormednessProblem::Reassigned(variable));
                    }
                    scope.define(&set.variable);
                }
                Element::Not(negation) => {
                    let mut inner = Scope::inside(scope, None);
                    self.sequence(&negation.body, &mut inner)?;
                    let names = inner.into_names();
                    scope.reserve(names);
                }
                Element::Group(group) => self.group(position, group, scope)?,
                Element::Combined(combined) => {
                    for source in &combined.sources {
                        self.sequence(&source.elements, &mut Scope::inside(scope, None))?;
                    }
                    scope.define(&combined.variable);
                }
            }
            // Everything but a triple pattern ends the block of patterns.
            self.blocks += 1;
        }
        Ok(())
    }
    fn group(
        &mut self,
        position: Position,
        group: &'a Group,
        scope: &mut Scope<'a, '_>,
    ) -> Outcome {
        let keys: HashSet<_> = group.keys.iter().collect();
        let mut inner = Scope::inside(scope, Some(&keys));
        self.sequence(&group.pattern, &mut inner)?;
        for key in &group.keys {
            if !inner.has_value(key) {
                let problem = WellFormednessProblem::UnboundGroupKey(key.clone());
                return Err((position, problem));
            }
        }
        let mut targets = HashSet::new();
        for aggregate in &group.aggregates {
            let target = &aggregate.variable;
            if scope.is_known(target) || inner.is_known(target) || !targets.insert(target) {
                let problem = WellFormednessProblem::ReassignedByAggregate(target.clone());
                return Err((aggregate.position, problem));
            }
            if let Some(argument) = aggregate.call.argument.variable()
                && !inner.has_value(argument)
            {
                let problem = WellFormednessProblem::NoValueInGroup(argument.clone());
                return Err((aggregate.position, problem));
            }
        }
        let names = inner.into_names();
        for variable in keys.into_iter().chain(targets) {
            scope.define(variable);
        }
        scope.reserve(names);
        Ok(())
    }
}
impl<'a, 'o> Scope<'a, 'o> {
    fn inside(scope: &'o Scope<'a, 'o>, keys: Option<&'o HashSet<&'a Variable>>) -> Self {
        Self {
            outer: Some(Outer { scope, keys }),
            ..Self::default()
        }
    }
    /// Whether it is in-scope.
    fn has_value(&self, variable: &Variable) -> bool {
        self.in_scope.contains(variable)
            || self.outer.as_ref().is_some_and(|outer| {
                outer.keys.is_none_or(|keys| keys.contains(variable))
                    && outer.scope.has_value(variable)
            })
    }
    /// Whether it is in-use: its name belongs to another scope.
    fn is_elsewhere(&self, variable: &Variable) -> bool {
        self.in_use.contains(variable)
            || self.outer.as_ref().is_some_and(|outer| {
                outer.scope.is_elsewhere(variable)
                    || outer.keys.is_some_and(|keys| {
                        !keys.contains(variable) && outer.scope.has_value(variable)
                    })
            })
    }
    fn is_known(&self, variable: &Variable) -> bool {
        self.has_value(variable) || self.is_elsewhere(variable)
    }
    fn define(&mut self, variable: &'a Variable) {
        if !self.has_value(variable) {
            self.in_scope.insert(variable);
        }
    }
    fn check_values(&self, position: Position, expression: &Expression) -> Outcome {
        let mut unbound = None;
        expression.visit_variables(&mut |variable| {
            if !self.has_value(variable) {
                unbound.get_or_insert(variable);
            }
        });
        unbound.map_or(Ok(()), |variable| {
            Err((position, WellFormednessProblem::NoValue(variable.clone())))
        })
    }
    /// The names that an inner sequence adds to those around it.
    fn into_names(self) -> impl Iterator<Item = &'a Variable> + use<'a> {
        self.in_scope.into_iter().chain(self.in_use)
    }
    /// After an inner sequence, its names that have no value here cannot be used again.
    fn reserve(&mut self, names: impl Iterator<Item = &'a Variable>) {
        for variable in names {
            if !self.has_value(variable) {
                self.in_use.insert(variable);
            }
        }
    }
}
