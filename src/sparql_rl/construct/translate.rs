use super::{
    ConstructError, ConstructQuery, Part, PartKind, Pattern, SubSelect,
    UnsupportedSparql as Unsupported, unbound::UnboundCheck,
};
use crate::sparql_rl::{
    AggregateAssignment, Assignment, Element, Group, MatchedGraph, Negation, Rule, RuleElement,
    RuleLimits, Target, parser::RuleParser,
};
use crate::sparql_syntax::{
    AggregateArgument, AggregateCall, AggregateFunction, BinaryOperator, BlankNode, Expression,
    ParseOptions, Position, Variable,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;
use std::collections::HashSet;

type Translated<T> = Result<T, ConstructError>;

/// Which parts a group can have besides triple patterns and filters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Within {
    Rule,
    Absent,
    Select,
}

/// Translates the parts of a group in the order in which a rule needs them.
struct Translation {
    /// The variables that have a value so far.
    // bounded: variables that one query names.
    known: HashSet<Variable>,
    /// Those that have one before the query starts.
    given: HashSet<Variable>,
}

impl ConstructQuery {
    /// Read a query that can use these prefixes.
    ///
    /// # Errors
    /// It is no `CONSTRUCT` query, or has a part of SPARQL that rules cannot have.
    pub(crate) fn parse<'p>(
        text: &str,
        prefixes: impl IntoIterator<Item = (&'p str, &'p Iri<String>)>,
        limits: &RuleLimits,
    ) -> Translated<Self> {
        let parser = RuleParser::new(text, &ParseOptions::default(), limits)?;
        parser.for_queries(prefixes).construct()
    }
    /// Leave out the templates that need one of these variables, unless the pattern gives it a
    /// value. They have none in any solution.
    pub(crate) fn without_values(mut self, missing: &[Variable]) -> Self {
        let mut given = HashSet::new();
        self.pattern.visit_given(&mut |variable| {
            given.insert(variable.clone());
        });
        self.head.retain(|template| {
            let mut has_all = true;
            template.visit_variables(&mut |variable| {
                has_all &= given.contains(variable) || !missing.contains(variable);
            });
            has_all
        });
        self
    }
    /// The rule that says the same, for the nodes of a target if there is one.
    ///
    /// # Errors
    /// A part of the query that a rule cannot say.
    pub(crate) fn into_rule(
        self,
        name: Option<Iri<String>>,
        target: Option<Target>,
    ) -> Translated<Rule> {
        UnboundCheck::of(&self)?;
        let position = self.position;
        let (graph, pattern) = self.pattern.graph();
        let mut known = HashSet::new();
        if let Some(target) = &target {
            target.pattern.visit_variables(&mut |variable| {
                known.insert(variable.clone());
            });
        }
        let mut translation = Translation {
            given: known.clone(),
            known,
        };
        let target = target.map(|target| RuleElement {
            position,
            element: Element::Target(target),
        });
        let mut body: Vec<_> = target.into_iter().collect();
        translation.elements(pattern, Within::Rule, &mut body)?;
        Ok(Rule {
            position,
            source: None,
            name,
            head: self.head,
            graph,
            body,
        })
    }
}
impl Pattern {
    /// The graph that it matches, and what it matches there.
    fn graph(mut self) -> (MatchedGraph, Self) {
        if let [
            Part {
                kind: PartKind::Base(inner),
                ..
            },
        ] = &mut self.parts[..]
        {
            return (MatchedGraph::Base, std::mem::take(inner));
        }
        (MatchedGraph::Everything, self)
    }
    /// Every variable to which it gives a value.
    fn visit_given<'a>(&'a self, visitor: &mut dyn FnMut(&'a Variable)) {
        for part in &self.parts {
            part.visit_given(visitor);
        }
    }
}
impl Part {
    fn visit_given<'a>(&'a self, visitor: &mut dyn FnMut(&'a Variable)) {
        match &self.kind {
            PartKind::Triple(triple) => triple.visit_variables(&mut |variable| visitor(variable)),
            PartKind::Bind(bind) => visitor(&bind.variable),
            PartKind::Base(inner) | PartKind::Nested(inner) => inner.visit_given(visitor),
            PartKind::Select(select) => {
                let aggregates = select.projection.aggregates.iter();
                let results = aggregates.map(|aggregate| &aggregate.variable);
                select
                    .projection
                    .variables
                    .iter()
                    .chain(results)
                    .for_each(visitor);
            }
            PartKind::Filter(_) | PartKind::Absent(_) => {}
        }
    }
    /// Whether it only tests solutions, and one of its variables is among these.
    fn tests_any_of(&self, variables: &HashSet<&Variable>) -> bool {
        let mut found = false;
        let mut look = |variable: &Variable| found |= variables.contains(variable);
        match &self.kind {
            PartKind::Filter(condition) => condition.visit_variables(&mut look),
            PartKind::Absent(pattern) => pattern.visit_all(&mut look),
            _ => {}
        }
        found
    }
}
impl Pattern {
    /// Every variable that it names.
    fn visit_all(&self, visitor: &mut dyn FnMut(&Variable)) {
        for part in &self.parts {
            part.visit_given(&mut |variable| visitor(variable));
            match &part.kind {
                PartKind::Filter(condition) => {
                    condition.visit_variables(&mut |variable| visitor(variable));
                }
                PartKind::Bind(bind) => {
                    bind.expression
                        .visit_variables(&mut |variable| visitor(variable));
                }
                PartKind::Absent(inner) | PartKind::Base(inner) | PartKind::Nested(inner) => {
                    inner.visit_all(visitor);
                }
                PartKind::Triple(_) | PartKind::Select(_) => {}
            }
        }
    }
    /// The same parts, with each test after the parts that give its variables a value.
    fn ordered(self, known: &HashSet<Variable>) -> Self {
        let mut moved = vec![false; self.parts.len()];
        // Variables that get their first value later on.
        let mut later = HashSet::new();
        for (index, part) in self.parts.iter().enumerate().rev() {
            moved[index] = part.tests_any_of(&later);
            part.visit_given(&mut |variable| {
                later.insert(variable);
            });
        }
        // The first value of a variable is what counts.
        let mut seen: HashSet<&Variable> = known.iter().collect();
        for (index, part) in self.parts.iter().enumerate() {
            if moved[index] {
                let mut waits = false;
                let mut look = |variable: &Variable| {
                    waits |= later.contains(variable) && !seen.contains(variable);
                };
                match &part.kind {
                    PartKind::Filter(condition) => condition.visit_variables(&mut look),
                    PartKind::Absent(pattern) => pattern.visit_all(&mut look),
                    _ => {}
                }
                moved[index] = waits;
            }
            part.visit_given(&mut |variable| {
                seen.insert(variable);
            });
        }
        let parts = self.parts.into_iter().zip(moved);
        let (last, first): (Vec<_>, Vec<_>) = parts.partition(|(_, is_moved)| *is_moved);
        Self {
            parts: first
                .into_iter()
                .chain(last)
                .map(|(part, _)| part)
                .collect(),
        }
    }
}
impl Translation {
    fn elements(
        &mut self,
        pattern: Pattern,
        within: Within,
        elements: &mut Vec<RuleElement>,
    ) -> Translated<()> {
        let mut pattern = pattern;
        // What is before a SELECT, which can repeat it.
        // bounded: `RuleLimits::body_elements`.
        let mut before: Vec<Part> = Vec::new();
        if matches!(pattern.parts.first(), Some(part) if matches!(part.kind, PartKind::Nested(_)))
            && let PartKind::Nested(inner) = pattern.parts.remove(0).kind
        {
            before.clone_from(&inner.parts);
            self.elements(inner, within, elements)?;
        }
        for part in pattern.ordered(&self.known).parts {
            let position = part.position;
            before.push(part.clone());
            let element = match part.kind {
                PartKind::Triple(triple) => {
                    triple.visit_variables(&mut |variable| {
                        self.known.insert(variable.clone());
                    });
                    Element::Triple(triple)
                }
                PartKind::Filter(condition) => {
                    let condition = condition.settled(&|one| self.known.contains(one));
                    if condition.is_always_true() {
                        continue;
                    }
                    Element::Filter(condition)
                }
                PartKind::Bind(bind) if within != Within::Absent => {
                    let expression = bind.expression.settled(&|one| self.known.contains(one));
                    self.known.insert(bind.variable.clone());
                    Element::Set(Assignment {
                        variable: bind.variable,
                        expression,
                    })
                }
                PartKind::Absent(inner) if within == Within::Rule => {
                    Element::Not(self.negation(inner)?)
                }
                PartKind::Select(select) if within == Within::Rule => {
                    let before = &before[..before.len() - 1];
                    let has_known_key = select.has_known_key();
                    let mut group = self.group(position, select, before)?;
                    if has_known_key {
                        // Without a key a rule always has a group, and here there is none if
                        // nothing matches.
                        let (count, is_some) = SubSelect::solutions(position);
                        group.aggregates.push(count);
                        let element = Element::Group(group);
                        elements.push(RuleElement { position, element });
                        Element::Filter(is_some)
                    } else {
                        Element::Group(group)
                    }
                }
                PartKind::Nested(_) if within == Within::Rule => {
                    return Err(ConstructError::unsupported(position, Unsupported::Group));
                }
                PartKind::Base(_) if within == Within::Rule => {
                    return Err(ConstructError::unsupported(position, Unsupported::Graph));
                }
                _ => return Err(ConstructError::unsupported(position, within.refusal())),
            };
            elements.push(RuleElement { position, element });
        }
        Ok(())
    }
    fn negation(&self, inner: Pattern) -> Translated<Negation> {
        let (graph, pattern) = inner.graph();
        let mut inside = Self {
            known: self.known.clone(),
            given: self.given.clone(),
        };
        let mut body = Vec::new();
        inside.elements(pattern, Within::Absent, &mut body)?;
        Ok(Negation { graph, body })
    }
    fn group(
        &mut self,
        position: Position,
        select: SubSelect,
        before: &[Part],
    ) -> Translated<Group> {
        let refuse = |part| Err(ConstructError::unsupported(position, part));
        let SubSelect {
            distinct,
            projection,
            mut pattern,
            keys,
        } = select;
        let same = |keys: &[Variable]| {
            let [one, other]: [HashSet<_>; 2] =
                [keys, &projection.variables].map(|all| all.iter().collect());
            one == other
        };
        match &keys {
            Some(keys) if !same(keys) => return Err(ConstructError::GroupKeys { position }),
            None if projection.aggregates.is_empty() => {
                if !distinct {
                    return refuse(Unsupported::Select);
                }
            }
            None if !projection.variables.is_empty() => {
                return Err(ConstructError::GroupKeys { position });
            }
            _ => {}
        }
        // The SELECT can start with one that repeats what is before it, for its keys.
        let mut known = self.given.clone();
        let first = pattern.parts.first();
        if matches!(first, Some(part) if matches!(part.kind, PartKind::Select(_))) {
            let PartKind::Select(repeated) = pattern.parts.remove(0).kind else {
                unreachable!("the first part is a SELECT");
            };
            if !repeated.only_repeats(before) {
                return refuse(Unsupported::SelectPart);
            }
            known.extend(repeated.projection.variables);
            // What it was in front of is in a group of its own.
            if let [
                Part {
                    kind: PartKind::Nested(inner),
                    ..
                },
            ] = &mut pattern.parts[..]
            {
                pattern = std::mem::take(inner);
            }
        }
        let mut inside = Self {
            known,
            given: HashSet::new(),
        };
        let mut elements = Vec::new();
        inside.elements(pattern, Within::Select, &mut elements)?;
        let mut variables = projection.variables.iter();
        if let Some(variable) = variables.find(|one| !inside.known.contains(*one)) {
            let variable = variable.clone();
            return Err(ConstructError::CanBeUnbound { position, variable });
        }
        self.known.extend(projection.variables.iter().cloned());
        let aggregates = projection.aggregates.iter();
        self.known
            .extend(aggregates.map(|one| one.variable.clone()));
        Ok(Group {
            keys: projection.variables,
            pattern: elements,
            aggregates: projection.aggregates,
        })
    }
}
impl Within {
    const fn refusal(self) -> Unsupported {
        match self {
            Self::Absent => Unsupported::ExistsPart,
            Self::Rule | Self::Select => Unsupported::SelectPart,
        }
    }
}
impl SubSelect {
    /// Whether the query was bound to a value of its only key.
    fn has_known_key(&self) -> bool {
        self.projection.variables.is_empty()
            && match &self.keys {
                Some(keys) => keys.is_empty(),
                None => self.projection.aggregates.is_empty(),
            }
    }
    /// The number of solutions, and whether there are some.
    fn solutions(position: Position) -> (AggregateAssignment, Expression) {
        // No query can name it.
        let variable = Variable::new(format!("solutions at {position}"));
        let zero = Iri::<String>::known("http://www.w3.org/2001/XMLSchema#integer");
        let zero = Literal::typed("0", zero).expect("0 is an integer");
        let is_some = Expression::Binary {
            operator: BinaryOperator::NotEqual,
            left: Box::new(Expression::Variable(variable.clone())),
            right: Box::new(Expression::Literal(zero)),
        };
        let call = AggregateCall {
            function: AggregateFunction::Count,
            distinct: false,
            argument: AggregateArgument::Solutions,
        };
        let count = AggregateAssignment {
            position,
            variable,
            call,
        };
        (count, is_some)
    }
    /// Whether it gives distinct values of what is `before` it, and nothing else.
    fn only_repeats(&self, before: &[Part]) -> bool {
        self.distinct
            && self.keys.is_none()
            && self.projection.aggregates.is_empty()
            && Shown::of(&self.pattern.parts) == Shown::of(before)
    }
}
/// Parts without what differs if a text repeats them: their places, and the names of blank nodes.
#[derive(PartialEq)]
struct Shown(Vec<PartKind>);
impl Shown {
    fn of(parts: &[Part]) -> Self {
        let mut shown = Self(Vec::new());
        let mut nodes = Vec::new();
        shown.add(parts, &mut nodes);
        shown
    }
    fn add(&mut self, parts: &[Part], nodes: &mut Vec<BlankNode>) {
        for part in parts {
            match &part.kind {
                PartKind::Nested(inner) => self.add(&inner.parts, nodes),
                PartKind::Triple(triple) => {
                    let mut triple = triple.clone();
                    triple.rename_blank_nodes(&mut |node| {
                        let place = nodes.iter().position(|known| known == node);
                        let place = place.unwrap_or_else(|| {
                            nodes.push(node.clone());
                            nodes.len() - 1
                        });
                        *node = BlankNode::Anonymous(place);
                    });
                    self.0.push(PartKind::Triple(triple));
                }
                other => self.0.push(other.clone()),
            }
        }
    }
}
