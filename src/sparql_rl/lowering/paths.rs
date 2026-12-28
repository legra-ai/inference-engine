//! Property paths with `*`, `+` and `?`, as relations with recursive rules. A path with `!` is one
//! too where solutions are counted, as each pair of nodes is one solution.
//!
//! A path gets a relation with pairs of nodes: where it starts and where it leads. It starts at
//! the end that has a value, if one has, and only from the values that the rest of the rule
//! gives it. So one node does not need the paths of the whole graph. The rules read only what is
//! new in each round, as all others do, and cycles end because the relation is a set.
use super::conjunction::Conjunction;
use super::expressions::Lowered;
use super::rule::{RuleLowering, Step};
use super::starts::Known;
use super::symbols::Atoms;
use super::walk::{Hop, Walk, Way};
use crate::sparql_rl::{Element, MatchedGraph, PathStart, RepeatedPath, RuleElement};
use crate::sparql_syntax::{Expression, Path, Position, TermPattern};
use datalog_structural_model::{Atom, BuiltinFilter, Literal, PredicateSymbol, Rule, Term};

/// Where the paths of a relation start.
#[derive(Clone)]
struct Seed {
    /// What gives the start its values.
    // bounded: as the body of one rule.
    literals: Vec<Literal>,
    /// `None` for every node.
    term: Option<Term>,
    itself: Itself,
}
/// Whether a start leads to itself where a path has no steps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Itself {
    /// Whatever it is, however the path goes on.
    Always,
    /// Also if it is no node of the graph, as the query names it.
    Named,
    /// Only if it is a node of the graph.
    IfNode,
    /// It is a node of the graph, so it does.
    Node,
}
impl Itself {
    /// For a path that only starts at nodes.
    const fn of_nodes(self) -> Self {
        match self {
            Self::Named => Self::IfNode,
            other => other,
        }
    }
    /// For what follows a hop.
    const fn after(self) -> Self {
        match self {
            Self::Always => Self::Always,
            _ => Self::Node,
        }
    }
}
/// Two terms with a relation of a path between them.
struct Between<'a>(&'a PredicateSymbol);
impl Between<'_> {
    fn atom(&self, from: Term, to: Term) -> Atom {
        Atom {
            predicate: self.0.clone(),
            terms: vec![from, to],
        }
    }
}
impl RuleLowering {
    /// Add elements of which some are paths. The patterns next to a path come before it, as they
    /// can give one of its ends a value.
    pub(super) fn sequence_with_paths(
        &mut self,
        elements: &[RuleElement],
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        // bounded: the elements.
        let (mut paths, mut filters) = (Vec::new(), Vec::new());
        for part in elements {
            match &part.element {
                Element::Path(path) => paths.push((part.position, path)),
                Element::Filter(condition) => filters.push((part, condition)),
                Element::Triple(_) | Element::Target(_) => {
                    self.sequence(std::slice::from_ref(part), graph, body)?;
                }
                _ => {
                    self.waiting(&mut paths, &mut filters, graph, body)?;
                    self.sequence(std::slice::from_ref(part), graph, body)?;
                }
            }
        }
        self.waiting(&mut paths, &mut filters, graph, body)
    }
    /// Add the paths that wait, those with a known end first, and the filters as soon as their
    /// variables have a value.
    fn waiting(
        &mut self,
        paths: &mut Vec<(Position, &RepeatedPath)>,
        filters: &mut Vec<(&RuleElement, &Expression)>,
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        loop {
            // bounded: the filters of one body.
            for (part, condition) in std::mem::take(filters) {
                let mut is_ready = true;
                condition.visit_variables(&mut |name| is_ready &= body.is_bound(&name.into()));
                if is_ready || paths.is_empty() {
                    self.sequence(std::slice::from_ref(part), graph, body)?;
                } else {
                    filters.push((part, condition));
                }
            }
            if paths.is_empty() {
                return Ok(());
            }
            let mut next = (Known::Nothing, 0);
            for (place, (position, path)) in paths.iter().enumerate() {
                for end in path.pattern.ends() {
                    let end = Atoms::pattern(graph).term(end, 0);
                    let end = end.map_err(|reason| (*position, reason))?;
                    next = next.min((body.known(&end), place));
                }
            }
            let (position, path) = paths.remove(next.1);
            let lowered = self.path(path, graph, body);
            lowered.map_err(|reason| (position, reason))?;
        }
    }
    fn path(
        &mut self,
        RepeatedPath { pattern, start }: &RepeatedPath,
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Lowered<()> {
        let [subject, object] = pattern.ends().map(|end| Atoms::pattern(graph).term(end, 0));
        let (subject, object) = (subject?, object?);
        let is_inverse = *start != PathStart::Value && body.known(&object) < body.known(&subject);
        let [from, to] = match is_inverse {
            true => [object, subject],
            false => [subject, object],
        };
        let walk = match &pattern.path {
            Path::Repeated(path, repetition) => Walk::new(path, *repetition, is_inverse)?,
            path => Walk::once(path, is_inverse)?,
        };
        let first = match is_inverse {
            true => &pattern.object,
            false => &pattern.subject,
        };
        let seed = match first {
            // Nothing can follow a literal, and no rule may say that it is a subject.
            TermPattern::Literal(_) => self.calculated(&from, Vec::new(), Self::constant(*start)),
            _ => self.seed(&from, *start, body),
        };
        let relation = self.reached(seed, &walk, graph);
        body.matches(Between(&relation).atom(from, to), || self.fresh());
        Ok(())
    }
    /// How a term that is no variable leads to itself.
    const fn constant(start: PathStart) -> Itself {
        match start {
            PathStart::Value => Itself::Always,
            PathStart::Named => Itself::Named,
            PathStart::Known => Itself::Node,
            // It is the value that a variable has from outside.
            PathStart::Node => Itself::IfNode,
        }
    }
    /// The values of the first end of a path.
    fn seed(&mut self, from: &Term, start: PathStart, body: &Conjunction) -> Seed {
        let Term::Variable(variable) = from else {
            return Seed {
                literals: Vec::new(),
                term: Some(from.clone()),
                itself: Self::constant(start),
            };
        };
        let outside = body
            .outside
            .as_ref()
            .filter(|outside| outside.gives(variable));
        let giving = match outside {
            Some(outside) => &outside.body,
            None if body.is_bound(variable) => body,
            None => {
                return Seed {
                    literals: Vec::new(),
                    term: None,
                    itself: Itself::Node,
                };
            }
        };
        let literals = giving.values_of(variable);
        let itself = match start {
            PathStart::Value => Itself::Always,
            PathStart::Known => Itself::Node,
            _ => Itself::IfNode,
        };
        if !giving.is_calculated(variable) {
            return Seed {
                literals,
                term: Some(from.clone()),
                itself,
            };
        }
        self.calculated(from, literals, itself)
    }
    /// No pattern can have a value before it is calculated. So these get a relation, and the path
    /// starts from its rows.
    fn calculated(&mut self, from: &Term, literals: Vec<Literal>, itself: Itself) -> Seed {
        let values = self.path_relation();
        let head = Between(&values).atom(from.clone(), from.clone());
        self.rules.push(Rule::new(head, literals));
        let value = self.term();
        Seed {
            literals: vec![Literal::Positive(
                Between(&values).atom(value.clone(), value.clone()),
            )],
            term: Some(value),
            itself,
        }
    }
    fn path_relation(&mut self) -> PredicateSymbol {
        self.own_atom("path", &[]).predicate
    }
    fn term(&mut self) -> Term {
        Term::Variable(self.fresh())
    }
    fn triple(graph: MatchedGraph, from: Term, by: Term, to: Term, is_inverse: bool) -> Literal {
        let (subject, object) = match is_inverse {
            true => (to, from),
            false => (from, to),
        };
        Literal::Positive(Atom {
            predicate: graph.relation(),
            terms: vec![subject, by, object],
        })
    }
    /// The relation with each start and the nodes to which a walk leads from it.
    fn reached(&mut self, seed: Seed, walk: &Walk, graph: MatchedGraph) -> PredicateSymbol {
        let reached = self.path_relation();
        let itself = Seed {
            itself: match walk.stays() {
                true => seed.itself,
                false => seed.itself.of_nodes(),
            },
            ..seed.clone()
        };
        if walk.has_zero {
            self.itself(&reached, &itself, graph);
        }
        if walk.has_many && walk.has_zero {
            self.go_on(&reached, &reached, walk, graph);
        } else if walk.has_many && walk.is_nested() {
            // A second copy of the paths inside would double with each level.
            let before = self.path_relation();
            self.itself(&before, &itself, graph);
            self.go_on(&before, &reached, walk, graph);
            let ends = [self.term(), self.term()];
            let [head, body] = [&before, &reached].map(|relation| {
                let [from, to] = ends.clone();
                Between(relation).atom(from, to)
            });
            self.rules
                .push(Rule::new(head, vec![Literal::Positive(body)]));
        } else {
            for way in &walk.ways {
                self.hops(&reached, way, seed.clone(), None, graph);
            }
            if walk.has_many {
                self.go_on(&reached, &reached, walk, graph);
            }
        }
        reached
    }
    /// Each start leads to itself.
    fn itself(&mut self, relation: &PredicateSymbol, seed: &Seed, graph: MatchedGraph) {
        let node = seed.term.clone().unwrap_or_else(|| self.term());
        let head = Between(relation).atom(node.clone(), node.clone());
        if seed.term.is_some() && seed.itself != Itself::IfNode {
            self.rules.push(Rule::new(head, seed.literals.clone()));
            return;
        }
        // The nodes of a graph are its subjects and objects.
        for is_inverse in [false, true] {
            let [by, other] = [self.term(), self.term()];
            let mut body = seed.literals.clone();
            body.push(Self::triple(graph, node.clone(), by, other, is_inverse));
            self.rules.push(Rule::new(head.clone(), body));
        }
    }
    /// A walk leads on from where it is `before`.
    fn go_on(
        &mut self,
        before: &PredicateSymbol,
        after: &PredicateSymbol,
        walk: &Walk,
        graph: MatchedGraph,
    ) {
        for way in &walk.ways {
            let [from, here] = [self.term(), self.term()];
            let known = Between(before).atom(from.clone(), here.clone());
            let seed = Seed {
                literals: vec![Literal::Positive(known)],
                term: Some(here),
                itself: Itself::Node,
            };
            self.hops(after, way, seed, Some(from), graph);
        }
    }
    /// The rule that a relation has the ends of one way. They start at a seed, or at a term that
    /// leads to the seed.
    fn hops(
        &mut self,
        relation: &PredicateSymbol,
        way: &Way,
        mut seed: Seed,
        from: Option<Term>,
        graph: MatchedGraph,
    ) {
        let mut here = seed.term.clone().unwrap_or_else(|| self.term());
        let from = from.unwrap_or_else(|| here.clone());
        if way.needs_node {
            seed.itself = seed.itself.of_nodes();
        }
        for hop in &way.hops {
            let next = self.term();
            let to = next.clone();
            match hop {
                Hop::Property {
                    property,
                    is_inverse,
                } => {
                    let by = property.clone();
                    let step = Self::triple(graph, here, by, to, *is_inverse);
                    seed.literals.push(step);
                }
                Hop::Other {
                    excluded,
                    is_inverse,
                } => {
                    let by = self.term();
                    let step = Self::triple(graph, here, by.clone(), to, *is_inverse);
                    seed.literals.push(step);
                    if !excluded.is_empty() {
                        seed.literals.push(Literal::Filter(BuiltinFilter::NotIn {
                            value: by,
                            candidates: excluded.clone(),
                        }));
                    }
                }
                Hop::Repeated(walk) => {
                    let inner = self.reached(seed.clone(), walk, graph);
                    let step = Between(&inner).atom(here, to);
                    seed.literals.push(Literal::Positive(step));
                }
            }
            seed.term = Some(next.clone());
            seed.itself = seed.itself.after();
            here = next;
        }
        let head = Between(relation).atom(from, here);
        self.rules.push(Rule::new(head, seed.literals));
    }
}
