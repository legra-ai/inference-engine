//! The values that a property shape calculates, as queries for checking data.
//!
//! The patterns are those that rules have for the same expressions. A query runs once for all
//! focus nodes, and starts with each of them as the value of `$this`.
use super::{choice::Choice, evaluation::Evaluation, rule::RuleReader};
use crate::shacl::{
    EvaluationFailure, IllFormed, ShapeError, ShapesGraph, expression::ExpressionReader,
    values::Values, vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, Element as Part, Expression, Group as Counted, Path, PathPattern, Position,
    Repetition, RuleElement, RuleLimits, Target, TermPattern, TriplesItem, UnaryOperator, Variable,
};
use crate::sparql_syntax::query::{
    Aggregate, AggregateKind, Computed, ComputedKind, Duplicates, Element, ElementKind, Group,
    GroupKey, Prebound, Projected, Projection, Query, QueryForm, Select, Value,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashSet;

/// What a property shape adds to the values that the data has.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalculatedValues {
    /// `sh:values`
    pub always: Option<CalculatedNodes>,
    /// `sh:defaultValue`, for a focus node without any value.
    pub otherwise: Option<CalculatedNodes>,
}
/// The nodes that an expression gives for a focus node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalculatedNodes {
    /// Each `SELECT` gives some of them.
    // bounded: `RuleLimits::rules`, as the other ones.
    pub nodes: Vec<Query>,
    /// The expression fails for a node if one of these says yes. They come first.
    pub failures: Vec<FailureQuery>,
}
/// An `ASK` that finds out whether an expression fails.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FailureQuery {
    pub query: Query,
    /// The property that says which part of the expression it is.
    pub property: &'static str,
    pub failure: EvaluationFailure,
}
impl CalculatedValues {
    /// Those of a shape. `derived` are the properties for which any shape calculates values.
    pub(in crate::shacl) fn read(
        shape: Values<'_>,
        derived: &HashSet<&str>,
    ) -> Result<Option<Self>, ShapeError> {
        let reader = ExpressionReader {
            owner: shape,
            derived,
        };
        let [always, otherwise] = v::DERIVED.map(|property| {
            let expression = reader.value(property)?;
            if expression.is_some() && !matches!(shape.one(v::PATH)?, Some(Term::Iri(_))) {
                return Err(shape.ill_formed(property, IllFormed::OnlyForPredicates));
            }
            let nodes = expression.map(|expression| {
                let mut translation = Translation::new(shape);
                let choices = translation.evaluation.nodes(&expression)?;
                translation.nodes(&choices)
            });
            nodes.transpose()
        });
        let (always, otherwise) = (always?, otherwise?);
        let has_some = always.is_some() || otherwise.is_some();
        Ok(has_some.then_some(Self { always, otherwise }))
    }
    /// The properties for which the shapes of a graph calculate values.
    pub(in crate::shacl) fn properties(graph: &ShapesGraph) -> HashSet<&str> {
        RuleReader::derived(graph)
    }
    /// Both kinds, with the property of the shape that has them.
    pub fn all(&self) -> impl Iterator<Item = (&'static str, &CalculatedNodes)> {
        let all = v::DERIVED.into_iter().zip([&self.always, &self.otherwise]);
        all.filter_map(|(property, nodes)| Some((property, nodes.as_ref()?)))
    }
}
impl CalculatedNodes {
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

/// Writes the patterns for one expression as queries.
struct Translation<'g> {
    evaluation: Evaluation<'g>,
    /// How many variables stand for an `EXISTS` or a count.
    tests: usize,
}
impl<'g> Translation<'g> {
    fn new(owner: Values<'g>) -> Self {
        Self {
            evaluation: Evaluation {
                rule: owner,
                focus: Some(TermPattern::Variable(Target::node())),
                most: RuleLimits::standard().rules(),
                names: 0,
                checks: Vec::new(),
                is_checked: false,
            },
            tests: 0,
        }
    }
    fn nodes(mut self, choices: &[Choice]) -> Result<CalculatedNodes, ShapeError> {
        let checks = std::mem::take(&mut self.evaluation.checks);
        let failures = checks.iter().map(|check| {
            Ok(FailureQuery {
                query: Self::query(
                    QueryForm::Ask,
                    Projection::none(),
                    self.group(&check.elements)?,
                ),
                property: check.property,
                failure: check.failure,
            })
        });
        let failures = failures.collect::<Result<_, ShapeError>>()?;
        let nodes = choices.iter().map(|choice| {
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
        });
        Ok(CalculatedNodes {
            nodes: nodes.collect::<Result<_, ShapeError>>()?,
            failures,
        })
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
        for part in parts {
            let kind = match &part.element {
                Part::Triple(pattern) => {
                    ElementKind::Triples(vec![TriplesItem::Triple(pattern.clone())])
                }
                Part::Path(path) => Self::path(&path.pattern),
                Part::Filter(expression) => ElementKind::Filter(Self::plain(expression.clone())),
                Part::Not(negation) => self.absence(&negation.body)?,
                Part::Set(set) => {
                    ElementKind::Bind(Self::plain(set.expression.clone()), set.variable.clone())
                }
                Part::Target(target) => Self::instances(target),
                Part::Group(counted) => self.counted(counted)?,
                Part::Conforming(_) => unreachable!("only the condition of a rule has it"),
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
    /// A path with `*` leads from a node to itself. In SPARQL that needs a statement with the
    /// node, and a focus node can be in none. Any other start comes from a statement.
    fn path(pattern: &PathPattern) -> ElementKind {
        let steps = ElementKind::Triples(vec![TriplesItem::Path(pattern.clone())]);
        let is_focus = pattern.subject == TermPattern::Variable(Target::node());
        let (true, TermPattern::Variable(end)) = (is_focus, &pattern.object) else {
            return steps;
        };
        let Some(more) = pattern.path.without_itself() else {
            return steps;
        };
        let itself = Self::plain(Expression::Variable(Target::node()));
        let itself = ElementKind::Bind(itself, end.clone());
        let more = ElementKind::Triples(vec![TriplesItem::Path(PathPattern {
            path: more,
            ..pattern.clone()
        })]);
        let parts = [itself, more].map(|kind| Group {
            elements: vec![Self::here(kind)],
        });
        ElementKind::Union(parts.into())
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
                            // A rule has no other aggregate for an expression.
                            kind: AggregateKind::Count,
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
impl Path {
    /// The same without the way from a node to itself, if it has that.
    fn without_itself(&self) -> Option<Self> {
        match self {
            Self::Repeated(path, Repetition::ZeroOrMore) => {
                Some(Self::Repeated(path.clone(), Repetition::OneOrMore))
            }
            Self::Inverse(path) => Some(Self::Inverse(Box::new(path.without_itself()?))),
            _ => None,
        }
    }
}
