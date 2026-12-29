use super::{
    ConstructError, ConstructQuery, Part, PartKind, Pattern, SubSelect,
    UnsupportedSparql as Unsupported, repeated::Shown,
};
use crate::sparql_rl::{
    AggregateAssignment, Assignment, Element, Group, Negation, Rule, RuleElement, RuleLimits,
    Target, parser::RuleParser,
};
use crate::sparql_syntax::{
    AggregateArgument, AggregateCall, AggregateFunction, BinaryOperator, Expression, ParseOptions,
    Position, Variable,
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
    /// Those of a `BIND` that has no value in the solutions of this rule.
    missing: HashSet<Variable>,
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
    pub(super) fn into_rule(
        self,
        name: Option<Iri<String>>,
        target: Option<Target>,
    ) -> Translated<Rule> {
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
            missing: HashSet::new(),
        };
        let target = target.map(|target| RuleElement {
            position,
            element: Element::Target(target),
        });
        let mut body: Vec<_> = target.into_iter().collect();
        translation.elements(pattern, Within::Rule, &mut body)?;
        let mut rule = Rule {
            position,
            source: None,
            name,
            head: self.head,
            graph,
            body,
        };
        rule.find_nodes();
        Ok(rule)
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
                PartKind::Path(path) => {
                    path.pattern.visit_variables(&mut |variable| {
                        self.known.insert(variable.clone());
                    });
                    Element::Path(path)
                }
                // It is for the solutions at the end of the group, and a rule tests them earlier.
                PartKind::Filter(condition) if condition.makes_blank_nodes() => {
                    return Err(ConstructError::unsupported(position, Unsupported::NewNode));
                }
                PartKind::Filter(condition) => {
                    let condition = self.settled(condition);
                    if condition.is_always_true() {
                        continue;
                    }
                    Element::Filter(condition)
                }
                PartKind::Bind(bind) if within != Within::Absent => {
                    let expression = self.settled(bind.expression);
                    self.known.insert(bind.variable.clone());
                    Element::Set(Assignment {
                        variable: bind.variable,
                        expression,
                    })
                }
                PartKind::Missing(bind) if within == Within::Rule => {
                    let expression = self.settled(bind.expression);
                    self.missing.insert(bind.variable);
                    Element::Filter(expression.has_none())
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
    /// An expression at this place, where only the known variables have a value.
    fn settled(&self, expression: Expression) -> Expression {
        let settled = expression.settled(&|one| self.known.contains(one));
        settled.failing_for(&|one| self.missing.contains(one) && !self.known.contains(one))
    }
    fn negation(&self, inner: Pattern) -> Translated<Negation> {
        let (graph, pattern) = inner.graph();
        let mut inside = Self {
            known: self.known.clone(),
            given: self.given.clone(),
            missing: self.missing.clone(),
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
            missing: HashSet::new(),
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
