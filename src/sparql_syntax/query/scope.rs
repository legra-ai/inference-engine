//! The rules for queries that are no grammar (SPARQL 1.2 Query, section 19.8 and its notes).
use super::{ComputedKind, ElementKind, GraphName, Group, Projection, Query, Select, Value};
use crate::sparql_syntax::{
    BlankNode, Expression, Position, SyntaxError, SyntaxErrorReason, TermPattern, TriplePattern,
    TriplesItem, Variable,
};
use std::collections::{BTreeSet, HashSet};

// bounded: by a text of limited length, as the labels.
pub(crate) type Scope = BTreeSet<Variable>;
type Checked<T = ()> = Result<T, SyntaxError>;

impl Query {
    /// Refuse a query that its own rules do not allow.
    pub fn check(&self) -> Checked {
        self.scope().map(drop)
    }
    /// The variables that can have a value where its projection or template reads them.
    pub fn scope(&self) -> Checked<Scope> {
        let [visible, _] = Checker::default().solutions(&self.select)?;
        Ok(visible)
    }
}
impl TriplesItem {
    fn visit_terms<'a>(&'a self, visitor: &mut impl FnMut(&'a TermPattern)) {
        match self {
            Self::Triple(TriplePattern {
                subject, object, ..
            }) => {
                subject.visit(visitor);
                object.visit(visitor);
            }
            Self::Path(path) => {
                path.subject.visit(visitor);
                path.object.visit(visitor);
            }
        }
    }
    fn visit_all_variables<'a>(&'a self, visitor: &mut impl FnMut(&'a Variable)) {
        match self {
            Self::Triple(triple) => triple.visit_variables(visitor),
            Self::Path(path) => path.visit_variables(visitor),
        }
    }
}

/// Goes through a query in the order of its text.
#[derive(Default)]
struct Checker<'q> {
    /// The labels of the basic graph patterns before this one.
    labels: HashSet<&'q BlankNode>,
}
impl<'q> Checker<'q> {
    /// The variables that a group can give values to.
    fn group(&mut self, group: &'q Group) -> Checked<Scope> {
        let mut scope = Scope::new();
        // The triples around a filter belong together, so their labels are complete after them.
        for element in &group.elements {
            let at = element.position;
            match &element.kind {
                ElementKind::Triples(items) => {
                    self.labels(at, items)?;
                    for item in items {
                        item.visit_all_variables(&mut |variable| {
                            scope.insert(variable.clone());
                        });
                    }
                }
                ElementKind::Filter(value) => self.value(value)?,
                ElementKind::Bind(value, variable) => {
                    self.value(value)?;
                    Self::assign(at, variable, &mut scope)?;
                }
                ElementKind::Group(inner) | ElementKind::Optional(inner) => {
                    scope.append(&mut self.group(inner)?);
                }
                ElementKind::Union(parts) => {
                    for part in parts {
                        scope.append(&mut self.group(part)?);
                    }
                }
                ElementKind::Minus(inner) => drop(self.group(inner)?),
                ElementKind::Graph(name, inner) => {
                    if let GraphName::Variable(variable) = name {
                        scope.insert(variable.clone());
                    }
                    scope.append(&mut self.group(inner)?);
                }
                ElementKind::Values(table) => scope.extend(table.variables.iter().cloned()),
                ElementKind::Select(select) => scope.append(&mut self.select(select)?),
            }
        }
        Ok(scope)
    }
    fn labels(&mut self, position: Position, items: &'q [TriplesItem]) -> Checked {
        let mut here = HashSet::new();
        for item in items {
            item.visit_terms(&mut |term| {
                if let TermPattern::BlankNode(node @ BlankNode::Labelled(_)) = term {
                    here.insert(node);
                }
            });
        }
        // The first one in the order of names, so that the error is always the same.
        if let Some(shared) = here.intersection(&self.labels).min() {
            let reason = SyntaxErrorReason::SharedBlankNode(shared.to_string());
            return Err(SyntaxError::new(position, reason));
        }
        self.labels.extend(here);
        Ok(())
    }
    fn assign(position: Position, variable: &Variable, scope: &mut Scope) -> Checked {
        if scope.insert(variable.clone()) {
            return Ok(());
        }
        let reason = SyntaxErrorReason::AssignedTwice(variable.to_string());
        Err(SyntaxError::new(position, reason))
    }
    fn value(&mut self, value: &'q Value) -> Checked {
        for part in &value.computed {
            match &part.kind {
                ComputedKind::Exists(group) => drop(self.group(group)?),
                ComputedKind::Aggregate(aggregate) => {
                    if let Some(argument) = &aggregate.argument {
                        self.value(argument)?;
                    }
                }
            }
        }
        Ok(())
    }
    /// The variables that the solutions of a query have.
    fn select(&mut self, select: &'q Select) -> Checked<Scope> {
        let [_, projected] = self.solutions(select)?;
        Ok(projected)
    }
    /// The variables that a query has before its projection, and those after it.
    fn solutions(&mut self, select: &'q Select) -> Checked<[Scope; 2]> {
        let mut inner = self.group(&select.pattern)?;
        for key in select.keys.iter().flatten() {
            self.value(&key.value)?;
            let is_own = matches!(&key.value.expression, Expression::Variable(own)
                if Some(own) == key.variable.as_ref());
            if let Some(variable) = &key.variable
                && !is_own
            {
                Self::assign(key.position, variable, &mut inner)?;
            }
        }
        if let Projection::Some(all) = &select.projection {
            for value in all.iter().filter_map(|one| one.value.as_ref()) {
                self.value(value)?;
            }
        }
        for value in &select.having {
            self.value(value)?;
        }
        for key in &select.order {
            self.value(&key.value)?;
        }
        let groups = select.has_groups();
        // They have their values before the expressions of SELECT.
        let tables = select.table.iter();
        let tabled = tables.flat_map(|table| table.variables.iter().cloned());
        Ok(match &select.projection {
            Projection::All if groups => {
                let reason = SyntaxErrorReason::StarWithGroups;
                return Err(SyntaxError::new(select.position, reason));
            }
            Projection::All => {
                inner.extend(tabled);
                [inner.clone(), inner]
            }
            Projection::Some(all) => {
                if groups {
                    // Only the keys are left of the variables of the pattern.
                    let keys = select.keys.iter().flatten();
                    inner = keys.filter_map(|key| key.variable.clone()).collect();
                }
                inner.extend(tabled);
                let mut scope = Scope::new();
                for one in all {
                    if groups {
                        one.check_single(&inner)?;
                    }
                    if one.value.is_some() {
                        Self::assign(one.position, &one.variable, &mut inner)?;
                    }
                    scope.insert(one.variable.clone());
                }
                [inner, scope]
            }
        })
    }
}
impl super::Projected {
    /// Refuse a variable that is no key of the groups and stands outside of the aggregates.
    fn check_single(&self, single: &Scope) -> Checked {
        let mut several = None;
        let mut check = |variable: &Variable| {
            if !single.contains(variable) && several.is_none() {
                several = Some(variable.to_string());
            }
        };
        match &self.value {
            None => check(&self.variable),
            Some(value) => value.expression.visit_variables(&mut |variable| {
                if !value.computed.iter().any(|part| part.variable == *variable) {
                    check(variable);
                }
            }),
        }
        several.map_or(Ok(()), |variable| {
            let reason = SyntaxErrorReason::Ungrouped(variable);
            Err(SyntaxError::new(self.position, reason))
        })
    }
}
impl Select {
    /// Whether its solutions are groups of those of the pattern.
    pub fn has_groups(&self) -> bool {
        let has_aggregate = |value: &Value| {
            let mut parts = value.computed.iter();
            parts.any(|part| matches!(part.kind, ComputedKind::Aggregate(_)))
        };
        let projected = match &self.projection {
            Projection::All => &[],
            Projection::Some(all) => all.as_slice(),
        };
        self.keys.is_some()
            || projected
                .iter()
                .filter_map(|one| one.value.as_ref())
                .chain(&self.having)
                .chain(self.order.iter().map(|key| &key.value))
                .any(has_aggregate)
    }
}
