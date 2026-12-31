//! Which rules can make new terms of their own results, again and again.
//!
//! This is the test for weak acyclicity: a graph of the places in the heads, with an edge from
//! each place that a rule reads a term from to each place where it writes the term. The edge is
//! marked if the rule makes a new term instead, and then there is one from every place that the
//! new term depends on. Without a circle through a marked edge there is an end to the new terms.
//! With one there can be an end too, so what is found here only may go on for ever.
use super::overlap::{Name, Overlap, TooManyComparisons, Work};
use super::templates::Templates;
use crate::sparql_rl::components::Components;
use crate::sparql_rl::{Element, MatchedGraph, Rule, RuleElement, RuleLimits, Target};
use crate::sparql_syntax::{
    Expression, Path, PredicatePattern, TermPattern, TriplePattern, Variable,
};
use iri_rfc3987::Iri;
use std::collections::{BTreeSet, HashMap};
use std::ptr;

type Grown<T> = Result<T, TooManyComparisons>;

/// A place in a template, or a variable of a rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Point(usize);
impl Point {
    /// Another place of the same triple, counted from this one.
    pub const fn after(self, offset: usize) -> Self {
        Self(self.0 + offset)
    }
}

/// Where a term goes.
#[derive(Clone, Copy, Debug)]
struct Edge {
    to: Point,
    /// Whether another term is made of it on the way.
    is_new: bool,
}

/// What stands in the same braces.
#[derive(Default)]
pub(super) struct Scope<'a> {
    // bounded: what one rule names.
    names: HashMap<Name<'a>, Point>,
    pub filters: Vec<&'a Expression>,
}

/// The classes that are, or are below, another one.
pub(crate) type Below<'b> = &'b dyn Fn(&Iri<String>) -> Vec<Iri<String>>;

pub(crate) struct Growth<'a> {
    pub(super) templates: Templates<'a>,
    /// The point of the subject of each template. Predicate and object follow it.
    pub(super) places: HashMap<*const TriplePattern, Point>,
    /// What [`Self::any`] gave for a property, or for all.
    // bounded: the properties that the rules name.
    pub(super) any: HashMap<Option<&'a Iri<String>>, Option<Point>>,
    // bounded: `Work`, as every edge counts.
    edges: Vec<Vec<Edge>>,
    /// Whether a point has only terms that no rule made.
    stated: Vec<bool>,
    work: Work,
    below: Below<'a>,
}
impl<'a> Growth<'a> {
    /// With more comparisons, looking for circles could take longer than the run.
    const COMPARISONS: usize = 1_000_000;

    /// The sets of rules, by their places here, that may never stop to give each other new terms.
    /// They all run together, and as often as there is something new. Empty if there are too many
    /// rules to find out.
    pub fn circles(rules: &[Rule], below: Below<'_>, limits: &RuleLimits) -> Vec<Vec<usize>> {
        Growth::graph(rules, below, limits)
            .map(|graph| graph.found(rules))
            .unwrap_or_default()
    }
    fn graph(rules: &'a [Rule], below: Below<'a>, limits: &RuleLimits) -> Grown<Self> {
        let mut graph = Self {
            templates: Templates::new(rules),
            places: HashMap::new(),
            any: HashMap::new(),
            edges: Vec::new(),
            stated: Vec::new(),
            work: Work::new(limits.comparisons().min(Self::COMPARISONS)),
            below,
        };
        for template in rules.iter().flat_map(|rule| &rule.head) {
            let subject = graph.triple();
            graph.places.insert(ptr::from_ref(template), subject);
        }
        for rule in rules {
            let scope = graph.elements(&rule.body, rule.graph)?;
            for template in &rule.head {
                graph.write(template, &scope)?;
            }
        }
        Ok(graph)
    }
    /// The rules of each circle through a marked edge.
    fn found(mut self, rules: &[Rule]) -> Vec<Vec<usize>> {
        for edges in &mut self.edges {
            edges.retain(|edge| !self.stated[edge.to.0]);
        }
        let next = |from: usize, place: usize| self.edges[from].get(place).map(|edge| edge.to.0);
        let components = Components::new(self.edges.len(), next);
        // bounded: the points, as everything here.
        let mut circles = BTreeSet::new();
        for (from, edges) in self.edges.iter().enumerate() {
            let circle = components.of[from];
            let mut new = edges.iter().filter(|edge| edge.is_new);
            if new.any(|edge| components.of[edge.to.0] == circle) {
                circles.insert(circle);
            }
        }
        let heads = rules.iter().enumerate();
        let writers: Vec<usize> = heads
            .flat_map(|(rule, one)| std::iter::repeat_n(rule, 3 * one.head.len()))
            .collect();
        let circles = circles.into_iter().map(|circle| {
            let places = components.members[circle].iter();
            let rules: BTreeSet<_> = places.filter_map(|place| writers.get(*place)).collect();
            rules.into_iter().copied().collect()
        });
        let circles: BTreeSet<Vec<usize>> = circles.collect();
        circles.into_iter().collect()
    }
    /// The point of the subject of a triple. Predicate and object follow it.
    pub(super) fn triple(&mut self) -> Point {
        let subject = self.point();
        self.point();
        self.point();
        subject
    }
    fn point(&mut self) -> Point {
        self.edges.push(Vec::new());
        self.stated.push(false);
        Point(self.edges.len() - 1)
    }
    pub(super) fn name(&mut self, scope: &mut Scope<'a>, name: Name<'a>) -> Point {
        *scope.names.entry(name).or_insert_with(|| self.point())
    }
    pub(super) fn edge(&mut self, from: Point, to: Point, is_new: bool) -> Grown<()> {
        self.work.charge()?;
        self.edges[from.0].push(Edge { to, is_new });
        Ok(())
    }
    /// The values that the elements give to their variables.
    pub(super) fn elements(
        &mut self,
        elements: &'a [RuleElement],
        graph: MatchedGraph,
    ) -> Grown<Scope<'a>> {
        let filters = elements.iter().filter_map(|part| match &part.element {
            Element::Filter(condition) => Some(condition),
            _ => None,
        });
        let mut scope = Scope {
            filters: filters.collect(),
            ..Scope::default()
        };
        for part in elements {
            match &part.element {
                Element::Triple(pattern) => self.pattern(&mut scope, pattern, graph, None)?,
                Element::Target(Target { pattern, class }) => {
                    let class = class.as_ref();
                    self.pattern(&mut scope, pattern, MatchedGraph::Everything, class)?;
                }
                Element::Path(path) => {
                    let path = &path.pattern;
                    let ends = path.ends().map(|end| {
                        let name = Name::of(end)?;
                        Some(self.name(&mut scope, name))
                    });
                    self.path(&path.path, ends, graph)?;
                }
                Element::Set(set) => {
                    let to = self.point();
                    match scope.stopped(set) {
                        Some(counted) => {
                            if let Some(from) = scope.variable(counted) {
                                self.edge(from, to, false)?;
                            }
                        }
                        None => self.value(&scope, &set.expression, false, to)?,
                    }
                    scope.names.insert(Name::Variable(&set.variable), to);
                }
                Element::Group(group) => {
                    let inner = self.elements(&group.pattern, graph)?;
                    for key in &group.keys {
                        let to = self.name(&mut scope, Name::Variable(key));
                        if let Some(from) = inner.variable(key) {
                            self.stated[to.0] |= self.stated[from.0];
                            self.edge(from, to, false)?;
                        }
                    }
                    for one in &group.aggregates {
                        let to = self.name(&mut scope, Name::Variable(&one.variable));
                        self.aggregate(&inner, &group.keys, &one.call, to)?;
                    }
                }
                Element::Combined(combined) => self.combined(&mut scope, combined, graph)?,
                // Nobody looked at what the query reads.
                Element::Constructed(_)
                | Element::Filter(_)
                | Element::Not(_)
                | Element::Conforming(_) => {}
            }
        }
        Ok(scope)
    }
    /// Read the terms of a pattern from all templates that it can match.
    fn pattern(
        &mut self,
        scope: &mut Scope<'a>,
        pattern: &'a TriplePattern,
        graph: MatchedGraph,
        class: Option<&Iri<String>>,
    ) -> Grown<()> {
        let names = [
            Name::of(&pattern.subject),
            Name::of_predicate(&pattern.predicate),
            Name::of(&pattern.object),
        ];
        let points = names.map(|name| name.map(|name| self.name(scope, name)));
        let mut is_stated = true;
        let is_all = class.is_none() && scope.takes_all(names);
        if graph == MatchedGraph::Everything && is_all {
            let property = match &pattern.predicate {
                PredicatePattern::Iri(property) => Some(property),
                PredicatePattern::Variable(_) => None,
            };
            if let Some(any) = self.any(property)? {
                is_stated = false;
                for (offset, point) in points.iter().enumerate() {
                    if let Some(point) = point {
                        self.edge(any.after(offset), *point, false)?;
                    }
                }
            }
        } else if graph == MatchedGraph::Everything {
            // bounded: the templates of the rules, by reference.
            let candidates: Vec<_> = self.templates.candidates(pattern).concat();
            let class = class.filter(|_| !candidates.is_empty());
            let classes = class.map(self.below);
            for (_, template) in candidates {
                self.work.charge()?;
                if !Overlap::exists(pattern, template, &mut self.work)?
                    || scope.refuses(names, template)
                    || !Self::has_class(template, classes.as_deref())
                {
                    continue;
                }
                is_stated = false;
                let place = self.places[&ptr::from_ref(template)];
                for (offset, point) in points.iter().enumerate() {
                    if let Some(point) = point {
                        self.edge(place.after(offset), *point, false)?;
                    }
                }
            }
        }
        if is_stated {
            for point in points.into_iter().flatten() {
                self.stated[point.0] = true;
            }
        }
        Ok(())
    }
    /// Whether what a template makes can be an instance of these classes.
    fn has_class(template: &TriplePattern, classes: Option<&[Iri<String>]>) -> bool {
        match (classes, &template.object) {
            (Some(classes), TermPattern::Iri(object)) => classes.contains(object),
            _ => true,
        }
    }
    /// Read a path from the templates with its properties. Its ends are the points.
    fn path(&mut self, path: &'a Path, ends: [Option<Point>; 2], graph: MatchedGraph) -> Grown<()> {
        let can_be_empty = path.can_be_empty();
        for (steps, end) in path.outer_steps().into_iter().zip(ends) {
            let Some(end) = end else { continue };
            let mut is_stated = !can_be_empty;
            for step in steps {
                if graph == MatchedGraph::Base {
                    continue;
                }
                if step.takes_all() {
                    if let Some(any) = self.any(step.property)? {
                        is_stated = false;
                        self.edge(any.after(step.offset()), end, false)?;
                    }
                    continue;
                }
                let pattern = TriplePattern::any(step.property);
                let candidates = self.templates.candidates(&pattern).concat();
                // bounded: the templates of the rules.
                let places: Vec<_> = candidates
                    .into_iter()
                    .filter(|(_, template)| step.takes(&template.predicate))
                    .map(|(_, template)| self.places[&ptr::from_ref(template)])
                    .collect();
                for place in places {
                    is_stated = false;
                    self.edge(place.after(step.offset()), end, false)?;
                }
            }
            self.stated[end.0] |= is_stated;
        }
        if let ([Some(start), Some(end)], true) = (ends, can_be_empty) {
            self.edge(start, end, false)?;
            self.edge(end, start, false)?;
        }
        Ok(())
    }
    /// Write the values of a solution into a template.
    fn write(&mut self, template: &'a TriplePattern, scope: &Scope<'a>) -> Grown<()> {
        let subject = self.places[&ptr::from_ref(template)];
        let predicate = Name::of_predicate(&template.predicate);
        let object = Name::of(&template.object);
        let names = [Name::of(&template.subject), predicate, object];
        for (offset, name) in names.into_iter().enumerate() {
            let to = subject.after(offset);
            match name {
                Some(name @ Name::Variable(_)) => {
                    if let Some(from) = scope.names.get(&name) {
                        self.edge(*from, to, false)?;
                    }
                }
                // Every solution has another node.
                Some(Name::BlankNode(_)) => self.of_solution(scope, &[], to)?,
                None => {}
            }
        }
        Ok(())
    }
    /// A new term for each solution, or each number of solutions, of a scope. It does not depend
    /// on the variables that are left out.
    pub(super) fn of_solution(
        &mut self,
        scope: &Scope<'a>,
        without: &[Variable],
        to: Point,
    ) -> Grown<()> {
        let way = Target::way();
        for (name, from) in &scope.names {
            let is_part = match name {
                Name::Variable(variable) => !without.contains(variable) && **variable != way,
                Name::BlankNode(_) => true,
            };
            if is_part {
                self.edge(*from, to, true)?;
            }
        }
        Ok(())
    }
}
impl Scope<'_> {
    pub fn variable(&self, variable: &Variable) -> Option<Point> {
        self.names.get(&Name::Variable(variable)).copied()
    }
    /// Whether a filter is false for the IRIs that a template has in the place of these names.
    fn refuses(&self, names: [Option<Name<'_>>; 3], template: &TriplePattern) -> bool {
        let predicate = match &template.predicate {
            PredicatePattern::Iri(iri) => Some(iri),
            PredicatePattern::Variable(_) => None,
        };
        let [subject, object] = [&template.subject, &template.object].map(|term| match term {
            TermPattern::Iri(iri) => Some(iri),
            _ => None,
        });
        let mut pairs = names.into_iter().zip([subject, predicate, object]);
        pairs.any(|pair| {
            let (Some(Name::Variable(variable)), Some(iri)) = pair else {
                return false;
            };
            let mut filters = self.filters.iter();
            filters.any(|filter| filter.holds_for(variable, iri) == Some(false))
        })
    }
}
impl<'a> Name<'a> {
    /// The name of a term. Those inside a triple term do not count: the variable has a part of
    /// what is written there.
    const fn of(term: &'a TermPattern) -> Option<Self> {
        match term {
            TermPattern::Variable(variable) => Some(Self::Variable(variable)),
            TermPattern::BlankNode(node) => Some(Self::BlankNode(node)),
            TermPattern::Iri(_) | TermPattern::Literal(_) | TermPattern::Triple(_) => None,
        }
    }
    const fn of_predicate(predicate: &'a PredicatePattern) -> Option<Self> {
        match predicate {
            PredicatePattern::Variable(variable) => Some(Self::Variable(variable)),
            PredicatePattern::Iri(_) => None,
        }
    }
}
