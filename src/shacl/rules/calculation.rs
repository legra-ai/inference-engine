//! What a shape calculates with node expressions, as queries for checking data.
//!
//! The patterns are those that rules have for the same expressions. A query runs once for all
//! focus nodes, and starts with each of them as the value of `$this`.
use super::{checks::PartName, choice::Choice, evaluation::Evaluation};
use crate::shacl::sparql::QueryReader;
use crate::shacl::{
    EvaluationFailure, ShapeError,
    expression::ExpressionReader,
    functions::{Known, Scope},
    values::Values,
    vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, AggregateFunction, BuiltInCall, BuiltInFunction, Element as Part,
    Expression, Group as Counted, Path, PathPattern, PathStart, Position, Repetition, RuleElement,
    RuleLimits, Target, TermPattern, TriplesItem, UnaryOperator, Variable,
};
use crate::sparql_syntax::query::{
    Aggregate, AggregateKind, Computed, ComputedKind, Duplicates, Element, ElementKind, Group,
    GroupKey, Prebound, Projected, Projection, Query, QueryForm, Select, Value,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashSet;

/// The nodes that an expression gives for a focus node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalculatedNodes {
    /// Each `SELECT` gives some of them.
    // bounded: `RuleLimits::rules`, as the other ones.
    pub nodes: Vec<Query>,
    /// The expression fails for a node if one of these says yes. They come first.
    pub failures: Vec<FailureQuery>,
}
/// The list of nodes that an expression gives for a focus node and a value node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalculatedList {
    /// Each `SELECT` gives nodes of the part with this number, and a part has a node once.
    // bounded: `RuleLimits::rules`, as the other one.
    pub parts: Vec<(usize, Query)>,
    /// Whether the only query gives the list as it is, with a node as often as it finds it.
    pub is_whole: bool,
    /// The expression fails if one of these says yes. They come first.
    pub failures: Vec<FailureQuery>,
}
/// An `ASK` that finds out whether an expression fails.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FailureQuery {
    pub query: Query,
    /// The property that says which part of the expression it is.
    pub part: PartName,
    pub failure: EvaluationFailure,
}
impl CalculatedNodes {
    /// Those of a node that is the value of a property of a shape, or of a statement about it.
    pub(in crate::shacl) fn read<'g>(
        shape: Values<'g>,
        (property, node): (&'static str, &'g Term),
        known: &Known<'g>,
        queries: &QueryReader<'g>,
    ) -> Result<Self, ShapeError> {
        if let Some(query) = queries.expression(shape, node, &Self::prebound(), known)? {
            return Ok(Self {
                nodes: vec![query],
                failures: Vec::new(),
            });
        }
        let reader = ExpressionReader {
            owner: shape,
            known,
            scope: Scope::FocusNode,
        };
        let expression = reader.expression(property, node)?;
        let mut translation = Translation::new(shape, known);
        // Only nodes without a value need the default.
        translation.evaluation.is_conditional = property == v::DERIVED[1];
        let choices = translation.evaluation.nodes(&expression)?;
        Ok(CalculatedNodes {
            failures: translation.failures()?,
            nodes: choices
                .iter()
                .map(|choice| translation.select(choice))
                .collect::<Result<_, _>>()?,
        })
    }
    /// What its queries start with.
    pub fn prebound() -> Prebound {
        Prebound {
            columns: vec![Target::node()],
            ..Prebound::default()
        }
    }
    pub fn queries(&self) -> impl Iterator<Item = &Query> {
        let failures = self.failures.iter().map(|failure| &failure.query);
        failures.chain(&self.nodes)
    }
}
impl CalculatedList {
    /// The list of a node that is the value of a property of a shape.
    pub(in crate::shacl) fn read<'g>(
        shape: Values<'g>,
        (property, node): (&'static str, &'g Term),
        known: &Known<'g>,
        queries: &QueryReader<'g>,
    ) -> Result<Self, ShapeError> {
        if let Some(query) = queries.expression(shape, node, &Self::prebound(), known)? {
            return Ok(Self {
                parts: vec![(0, query)],
                is_whole: true,
                failures: Vec::new(),
            });
        }
        let reader = ExpressionReader {
            owner: shape,
            known,
            scope: Scope::ValueNode,
        };
        let expression = reader.expression(property, node)?;
        let mut translation = Translation::new(shape, known);
        let parts = translation.evaluation.parts(&expression)?;
        let failures = translation.failures()?;
        let parts = parts.iter().enumerate();
        let parts = parts.flat_map(|(part, choices)| choices.iter().map(move |one| (part, one)));
        let parts = parts.map(|(part, choice)| Ok((part, translation.select(choice)?)));
        Ok(Self {
            parts: parts.collect::<Result<_, ShapeError>>()?,
            is_whole: false,
            failures,
        })
    }
    /// What its queries start with.
    pub fn prebound() -> Prebound {
        Prebound {
            columns: vec![Target::node(), Evaluation::value_node()],
            ..Prebound::default()
        }
    }
    pub fn queries(&self) -> impl Iterator<Item = &Query> {
        let failures = self.failures.iter().map(|failure| &failure.query);
        failures.chain(self.parts.iter().map(|(_, query)| query))
    }
}

/// Writes the patterns for one expression as queries.
struct Translation<'g> {
    evaluation: Evaluation<'g>,
    /// How many variables stand for an `EXISTS`, a count or the end of a path.
    tests: usize,
}
impl<'g> Translation<'g> {
    fn new(owner: Values<'g>, known: &'g Known<'g>) -> Self {
        Self {
            evaluation: Evaluation {
                rule: owner,
                focus: Some(TermPattern::Variable(Target::node())),
                most: RuleLimits::standard().rules(),
                names: 0,
                checks: Vec::new(),
                is_checked: false,
                known,
                arguments: Vec::new(),
                bound: HashSet::new(),
                called: 0,
                is_conditional: false,
            },
            tests: 0,
        }
    }
    /// How the expression can fail that was evaluated.
    fn failures(&mut self) -> Result<Vec<FailureQuery>, ShapeError> {
        let checks = std::mem::take(&mut self.evaluation.checks);
        let failures = checks.iter().map(|check| {
            Ok(FailureQuery {
                query: Self::query(
                    QueryForm::Ask,
                    Projection::none(),
                    self.group(&check.elements)?,
                ),
                part: check.part.clone(),
                failure: check.failure,
            })
        });
        failures.collect()
    }
    fn select(&mut self, choice: &Choice) -> Result<Query, ShapeError> {
        let projected = Projected {
            position: Position::START,
            variable: Variable::new("result".to_owned()),
            value: Some(Self::plain(choice.node.clone().into())),
        };
        Ok(Self::query(
            QueryForm::Select,
            Projection::Some(vec![projected]),
            self.group(&choice.elements)?,
        ))
    }
    const fn query(form: QueryForm, projection: Projection, pattern: Group) -> Query {
        Query {
            form,
            select: Select::new(Position::START, Duplicates::Keep, projection, pattern),
        }
    }
    const fn plain(expression: Expression) -> Value {
        Value {
            expression,
            computed: Vec::new(),
        }
    }
    fn group(&mut self, parts: &[RuleElement]) -> Result<Group, ShapeError> {
        // bounded: by the size of one expression.
        let mut elements = Vec::with_capacity(parts.len());
        let mut parts = parts.iter().peekable();
        while let Some(part) = parts.next() {
            let kind = match &part.element {
                Part::Triple(pattern) => {
                    ElementKind::Triples(vec![TriplesItem::Triple(pattern.clone())])
                }
                Part::Path(path) => {
                    let whole = self.whole_path(&path.pattern, &mut parts);
                    let kinds = self.path(path.start, whole);
                    elements.extend(kinds.into_iter().map(Self::here));
                    continue;
                }
                Part::Filter(expression) => ElementKind::Filter(Self::plain(expression.clone())),
                Part::Not(negation) => self.absence(&negation.body)?,
                Part::Set(set) => {
                    ElementKind::Bind(Self::plain(set.expression.clone()), set.variable.clone())
                }
                Part::Target(target) => Self::instances(target),
                Part::Group(counted) => self.counted(counted)?,
                Part::Conforming(_) | Part::Constructed(_) => {
                    unreachable!("only rules have it")
                }
            };
            elements.push(Self::here(kind));
        }
        Ok(Group { elements })
    }
    const fn here(kind: ElementKind) -> Element {
        Element {
            position: Position::START,
            kind,
        }
    }
    /// A path that can be empty leads from a node to itself. In SPARQL that needs a statement
    /// with the node, and a focus node, a value node, a constant or what is calculated can be in
    /// none.
    fn path(&mut self, start: PathStart, mut pattern: PathPattern) -> Vec<ElementKind> {
        let TermPattern::Variable(end) = pattern.object.clone() else {
            return vec![Self::steps(pattern)];
        };
        // Otherwise the evaluation has a case of its own for a node without statements.
        if start == PathStart::Node || !pattern.path.can_be_empty() {
            return vec![Self::steps(pattern)];
        }
        let start = Expression::from(pattern.subject.clone());
        let given = [Target::node(), Evaluation::value_node()];
        match &pattern.subject {
            TermPattern::Variable(variable) if !given.contains(variable) => {
                if !self.evaluation.bound.contains(variable) {
                    return vec![Self::steps(pattern)];
                }
                // A part of a `UNION` cannot see what is calculated before it.
                self.tests += 1;
                let other = Variable::new(format!("test {}", self.tests));
                pattern.object = TermPattern::Variable(other.clone());
                let end_or_start = Expression::BuiltIn(BuiltInCall {
                    function: BuiltInFunction::Coalesce,
                    arguments: vec![Expression::Variable(other), start],
                    base: None,
                });
                vec![
                    Self::either([Vec::new(), vec![Self::steps(pattern)]]),
                    ElementKind::Bind(Self::plain(end_or_start), end),
                ]
            }
            _ => {
                let itself = ElementKind::Bind(Self::plain(start), end);
                vec![Self::either([vec![itself], vec![Self::steps(pattern)]])]
            }
        }
    }
    fn steps(pattern: PathPattern) -> ElementKind {
        ElementKind::Triples(vec![TriplesItem::Path(pattern)])
    }
    fn either(parts: [Vec<ElementKind>; 2]) -> ElementKind {
        let parts = parts.map(|kinds| Group {
            elements: kinds.into_iter().map(Self::here).collect(),
        });
        ElementKind::Union(parts.into())
    }
    /// The path from here on, with the parts that go on where it ends. Nothing else has the
    /// nodes in between, but for an argument of a function.
    fn whole_path<'p>(
        &self,
        first: &PathPattern,
        rest: &mut std::iter::Peekable<impl Iterator<Item = &'p RuleElement>>,
    ) -> PathPattern {
        let mut whole = first.clone();
        // bounded: by the size of one expression.
        let mut steps = vec![whole.path];
        while let Some(Part::Path(next)) = rest.peek().map(|part| &part.element)
            && next.pattern.subject == whole.object
            && !self.is_argument(&whole.object)
        {
            steps.push(next.pattern.path.clone());
            whole.object = next.pattern.object.clone();
            rest.next();
        }
        whole.path = match steps.len() {
            1 => steps.remove(0),
            _ => Path::Sequence(steps),
        };
        whole
    }
    fn is_argument(&self, node: &TermPattern) -> bool {
        matches!(node, TermPattern::Variable(variable) if self.evaluation.bound.contains(variable))
    }
    fn instances(target: &Target) -> ElementKind {
        let mut items = vec![TriplesItem::Triple(target.pattern.clone())];
        if let Some(class) = &target.class {
            let subclass = Path::Predicate(Iri::<String>::known(v::SUBCLASS));
            items.push(TriplesItem::Path(PathPattern {
                subject: target.pattern.object.clone(),
                path: Path::Repeated(Box::new(subclass), Repetition::ZeroOrMore),
                object: TermPattern::Iri(class.clone()),
            }));
        }
        ElementKind::Triples(items)
    }
    /// `{ SELECT $this (COUNT(DISTINCT ?node) AS ?number) { } GROUP BY $this }`
    fn counted(&mut self, counted: &Counted) -> Result<ElementKind, ShapeError> {
        let keys = counted.keys.iter();
        let projected = keys.clone().map(|key| Projected {
            position: Position::START,
            variable: key.clone(),
            value: None,
        });
        let mut projected: Vec<_> = projected.collect();
        for one in &counted.aggregates {
            let AggregateArgument::Variable(argument) = &one.call.argument else {
                unreachable!("an expression counts the values of a variable");
            };
            let argument = Self::plain(Expression::Variable(argument.clone()));
            self.tests += 1;
            let variable = Variable::new(format!("test {}", self.tests));
            projected.push(Projected {
                position: Position::START,
                variable: one.variable.clone(),
                value: Some(Value {
                    expression: Expression::Variable(variable.clone()),
                    computed: vec![Computed {
                        position: Position::START,
                        variable,
                        kind: ComputedKind::Aggregate(Aggregate {
                            kind: match one.call.function {
                                AggregateFunction::Count => AggregateKind::Count,
                                AggregateFunction::Min => AggregateKind::Min,
                                _ => unreachable!("an expression only counts, and takes the least"),
                            },
                            distinct: one.call.distinct,
                            argument: Some(Box::new(argument)),
                        }),
                    }],
                }),
            });
        }
        let keys = keys.map(|key| GroupKey {
            position: Position::START,
            value: Self::plain(Expression::Variable(key.clone())),
            variable: Some(key.clone()),
        });
        let keys: Vec<_> = keys.collect();
        let pattern = self.group(&counted.pattern)?;
        let projection = Projection::Some(projected);
        let mut select = Select::new(Position::START, Duplicates::Keep, projection, pattern);
        // Without a key there is one group, also if nothing matches.
        select.keys = (!keys.is_empty()).then_some(keys);
        Ok(ElementKind::Select(Box::new(select)))
    }
    /// `FILTER NOT EXISTS { }`
    fn absence(&mut self, body: &[RuleElement]) -> Result<ElementKind, ShapeError> {
        self.tests += 1;
        let variable = Variable::new(format!("test {}", self.tests));
        let exists = Expression::Variable(variable.clone());
        Ok(ElementKind::Filter(Value {
            expression: Expression::Unary {
                operator: UnaryOperator::Not,
                operand: Box::new(exists),
            },
            computed: vec![Computed {
                position: Position::START,
                variable,
                kind: ComputedKind::Exists(self.group(body)?),
            }],
        }))
    }
}
