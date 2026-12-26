//! What a node expression gives, as patterns of a rule.
//!
//! An expression gives a list of nodes, and a triple rule only needs to know which ones. So
//! each expression becomes some `Choice`s, and its nodes are those of all choices together.
use crate::shacl::{
    EvaluationFailure, ShapeError, ShapeProblem, expression::Expression, values::Values,
    vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, AggregateAssignment, AggregateCall, AggregateFunction, Element, Group,
    MatchedGraph, Negation, Position, PredicatePattern, RuleElement, Target, TermPattern,
    TriplePattern, Variable,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Subject, Term, Triple};
use shacl_structural_model::{Aggregate, ExpressionForm, ShaclPath};
use std::collections::HashSet;

type Evaluated<T> = Result<T, ShapeError>;
type Form = ExpressionForm<Term>;

/// Nodes that one pattern gives.
#[derive(Clone, Debug)]
pub(super) struct Choice {
    // bounded: by the size of one expression.
    pub elements: Vec<RuleElement>,
    /// A constant, or a variable that the pattern gives a value.
    pub node: TermPattern,
}
/// When a condition is true, and when it is not.
struct Truth {
    /// One of these patterns has a match.
    // bounded: `Evaluation::most`.
    holds: Vec<Vec<RuleElement>>,
    /// This one has a match. `None` if that cannot be.
    fails: Option<Vec<RuleElement>>,
}
/// One property of a path, forwards or backwards.
#[derive(Clone, Copy)]
struct Step<'p> {
    property: &'p Iri<String>,
    is_inverse: bool,
}

/// Translates the expressions of one rule, for one focus node.
pub(super) struct Evaluation<'g> {
    pub rule: Values<'g>,
    /// The focus node, or the variable that has it. A global rule has none.
    pub focus: Option<TermPattern>,
    /// More choices than this are too many.
    pub most: usize,
    /// How many variables have a name.
    pub names: usize,
}
impl Evaluation<'_> {
    pub fn nodes(&mut self, expression: &Expression) -> Evaluated<Vec<Choice>> {
        if let Some(constants) = Self::constants(expression) {
            let choices = constants.into_iter().map(|term| self.constant(term));
            return choices.collect();
        }
        match expression.form() {
            Form::Var(_) => Ok(vec![Choice::of(self.focus()?)]),
            Form::PathValues {
                path, focus_node, ..
            } => self.path_values(path, focus_node.as_deref()),
            Form::InstancesOf(classes) => self.instances(classes),
            Form::Distinct(inner) => self.nodes(inner),
            Form::Concat(members) => {
                let mut all = Vec::new();
                for member in members {
                    all.extend(self.nodes(member)?);
                    self.refuse_too_many(all.len())?;
                }
                Ok(all)
            }
            Form::Aggregate { input, .. } => self.count(input),
            Form::Exists(_) => {
                let truth = self.truth(expression)?;
                let holds = truth.holds.into_iter().map(|elements| (elements, true));
                let fails = truth.fails.into_iter().map(|elements| (elements, false));
                let choices = holds.chain(fails).map(|(elements, value)| Choice {
                    elements,
                    node: TermPattern::Literal(Self::boolean(value)),
                });
                Ok(choices.collect())
            }
            Form::If {
                condition,
                branches,
            } => {
                let truth = self.truth(condition)?;
                let mut all = Vec::new();
                let cases = [
                    (truth.holds, branches.then()),
                    (truth.fails.into_iter().collect(), branches.otherwise()),
                ];
                for (conditions, branch) in cases {
                    let Some(branch) = branch else { continue };
                    // A branch that cannot be reached is not evaluated, and so cannot fail.
                    if conditions.is_empty() {
                        continue;
                    }
                    let nodes = self.nodes(branch)?;
                    self.refuse_too_many(all.len() + conditions.len().saturating_mul(nodes.len()))?;
                    for condition in &conditions {
                        all.extend(nodes.iter().map(|choice| Choice {
                            elements: [&condition[..], &choice.elements].concat(),
                            node: choice.node.clone(),
                        }));
                    }
                }
                Ok(all)
            }
            _ => unreachable!("the reader refuses all other expressions"),
        }
    }
    /// The nodes, if they are the same for every graph and focus node.
    fn constants(expression: &Expression) -> Option<Vec<&Term>> {
        match expression.form() {
            Form::Constant(term) => Some(vec![term]),
            Form::Empty => Some(Vec::new()),
            // There are no variables in a rule, and a name without a value gives nothing.
            Form::Var(name) => (!name.is_focus_node()).then(Vec::new),
            Form::List(members) => Some(members.iter().collect()),
            Form::Distinct(inner) => {
                let mut nodes = Self::constants(inner)?;
                let mut seen = HashSet::new();
                nodes.retain(|node| seen.insert(*node));
                Some(nodes)
            }
            Form::Concat(members) => {
                let members = members.iter().map(|member| Self::constants(member));
                Some(members.collect::<Option<Vec<_>>>()?.concat())
            }
            _ => None,
        }
    }
    /// How many nodes there are, if that is the same for every graph and focus node.
    fn length(expression: &Expression) -> Option<usize> {
        if let Some(constants) = Self::constants(expression) {
            return Some(constants.len());
        }
        match expression.form() {
            Form::Var(_) | Form::Exists(_) => Some(1),
            Form::Aggregate {
                aggregate: Aggregate::Count,
                ..
            } => Some(1),
            Form::Distinct(inner) => Self::length(inner).filter(|length| *length < 2),
            Form::Concat(members) => members.iter().map(|member| Self::length(member)).sum(),
            _ => None,
        }
    }
    fn unsupported<T>(&self, property: &str) -> Evaluated<T> {
        Err(self.rule.error(property, ShapeProblem::Unsupported))
    }
    fn failure(&self, property: &str, failure: EvaluationFailure) -> ShapeError {
        self.rule.error(property, ShapeProblem::Failure(failure))
    }
    pub fn refuse_too_many(&self, choices: usize) -> Evaluated<()> {
        if choices > self.most {
            let problem = ShapeProblem::TooManyRules(self.most);
            return Err(self.rule.error(v::OBJECT, problem));
        }
        Ok(())
    }
    fn focus(&self) -> Evaluated<TermPattern> {
        let failure = || self.failure(v::VAR, EvaluationFailure::NoFocusNode);
        self.focus.clone().ok_or_else(failure)
    }
    fn fresh(&mut self) -> Variable {
        self.names += 1;
        Variable::new(format!("node {}", self.names))
    }
    fn boolean(value: bool) -> Literal {
        Self::literal(value.to_string(), v::XSD_BOOLEAN)
    }
    fn literal(text: String, datatype: &'static str) -> Literal {
        let literal = Literal::typed(text, Iri::<String>::known(datatype));
        literal.expect("the datatype needs no language")
    }
    fn constant(&self, term: &Term) -> Evaluated<Choice> {
        let node = Self::pattern(term).ok_or_else(|| {
            // It is a triple term, in which a blank node is no constant.
            self.rule.error(v::OBJECT, ShapeProblem::Unsupported)
        })?;
        Ok(Choice::of(node))
    }
    fn pattern(term: &Term) -> Option<TermPattern> {
        Some(match term {
            Term::Iri(iri) => TermPattern::Iri(iri.clone()),
            Term::Literal(literal) => TermPattern::Literal(literal.clone()),
            Term::BlankNode(_) => return None,
            Term::Triple(triple) => TermPattern::Triple(Box::new(Self::triple(triple)?)),
            Term::Extension(never) => match *never {},
        })
    }
    fn triple(triple: &Triple) -> Option<TriplePattern> {
        let Subject::Iri(subject) = triple.subject() else {
            return None;
        };
        Some(TriplePattern {
            subject: TermPattern::Iri(subject.clone()),
            predicate: PredicatePattern::Iri(triple.predicate().clone()),
            object: Self::pattern(triple.object())?,
        })
    }

    /// The nodes at the end of a path.
    fn path_values(
        &mut self,
        path: &ShaclPath,
        start: Option<&Expression>,
    ) -> Evaluated<Vec<Choice>> {
        let starts = match start {
            None => vec![Choice::of(self.focus()?)],
            Some(start) => match Self::length(start) {
                Some(0) => return Ok(Vec::new()),
                // Each choice is for other cases.
                Some(1) => self.nodes(start)?,
                Some(_) => {
                    let failure = EvaluationFailure::SeveralFocusNodes;
                    return Err(self.failure(v::FOCUS_NODE, failure));
                }
                // Whether it fails depends on the data.
                None => return self.unsupported(v::FOCUS_NODE),
            },
        };
        let ways = self.ways(path, false)?;
        self.refuse_too_many(starts.len().saturating_mul(ways.len()))?;
        let mut all = Vec::new();
        for start in &starts {
            for way in &ways {
                all.extend(self.walk(start.clone(), way));
            }
        }
        Ok(all)
    }
    /// The sequences of properties that a path stands for.
    fn ways<'p>(&self, path: &'p ShaclPath, is_inverse: bool) -> Evaluated<Vec<Vec<Step<'p>>>> {
        Ok(match path {
            ShaclPath::Predicate(property) => vec![vec![Step {
                property,
                is_inverse,
            }]],
            ShaclPath::Inverse(path) => self.ways(path, !is_inverse)?,
            ShaclPath::Alternative(paths) => {
                let mut all = Vec::new();
                for path in paths {
                    all.extend(self.ways(path, is_inverse)?);
                    self.refuse_too_many(all.len())?;
                }
                all
            }
            ShaclPath::ZeroOrOne(path) => {
                let mut all = self.ways(path, is_inverse)?;
                all.push(Vec::new());
                all
            }
            ShaclPath::Sequence(paths) => {
                let mut all = vec![Vec::new()];
                let mut parts: Vec<_> = paths.iter().collect();
                if is_inverse {
                    parts.reverse();
                }
                for part in parts {
                    let ways = self.ways(part, is_inverse)?;
                    self.refuse_too_many(all.len().saturating_mul(ways.len()))?;
                    let longer = all
                        .iter()
                        .flat_map(|way| ways.iter().map(|next| [&way[..], next].concat()));
                    all = longer.collect();
                }
                all
            }
            ShaclPath::ZeroOrMore(_) => return self.unsupported(v::ZERO_OR_MORE),
            ShaclPath::OneOrMore(_) => return self.unsupported(v::ONE_OR_MORE),
        })
    }
    /// `None` if no graph has such triples.
    fn walk(&mut self, start: Choice, way: &[Step<'_>]) -> Option<Choice> {
        let mut choice = start;
        for step in way {
            let next = TermPattern::Variable(self.fresh());
            let here = std::mem::replace(&mut choice.node, next.clone());
            let (subject, object) = match step.is_inverse {
                true => (next, here),
                false => (here, next),
            };
            if !matches!(subject, TermPattern::Variable(_) | TermPattern::Iri(_)) {
                return None;
            }
            choice.elements.push(
                Element::Triple(TriplePattern {
                    subject,
                    predicate: PredicatePattern::Iri(step.property.clone()),
                    object,
                })
                .here(),
            );
        }
        Some(choice)
    }
    fn instances(&mut self, classes: &Expression) -> Evaluated<Vec<Choice>> {
        let Some(classes) = Self::constants(classes) else {
            return self.unsupported(v::INSTANCES_OF);
        };
        let choices = classes.into_iter().map(|class| {
            let Term::Iri(class) = class else {
                return Err(self.failure(v::INSTANCES_OF, EvaluationFailure::NoClass));
            };
            let node = self.fresh();
            let target = Target::instances(node.clone(), self.fresh(), class.clone());
            Ok(Choice {
                elements: vec![Element::Target(target).here()],
                node: TermPattern::Variable(node),
            })
        });
        choices.collect()
    }

    /// The number of nodes that an expression gives.
    fn count(&mut self, input: &Expression) -> Evaluated<Vec<Choice>> {
        let number = |count: usize| {
            let count = Self::literal(count.to_string(), v::XSD_INTEGER);
            Choice::of(TermPattern::Literal(count))
        };
        if let Some(length) = Self::length(input) {
            // It fails if a part does.
            self.nodes(input)?;
            return Ok(vec![number(length)]);
        }
        let mut set = input;
        while let Form::Distinct(inner) = set.form() {
            set = inner;
        }
        // Only these give each node once. Other lists can have a node more often.
        if !matches!(set.form(), Form::PathValues { .. } | Form::InstancesOf(_)) {
            return self.unsupported(v::COUNT);
        }
        let mut choices = self.nodes(set)?;
        let choice = match (choices.pop(), choices.is_empty()) {
            (None, _) => return Ok(vec![number(0)]),
            (Some(choice), true) => choice,
            // A node of two choices would count twice.
            _ => return self.unsupported(v::COUNT),
        };
        let TermPattern::Variable(counted) = choice.node else {
            return Ok(vec![number(1)]);
        };
        if choice.elements.is_empty() {
            return Ok(vec![number(1)]);
        }
        if !choice.elements.iter().all(RuleElement::is_plain) {
            return self.unsupported(v::COUNT);
        }
        let keys: Vec<_> = match &self.focus {
            Some(TermPattern::Variable(focus)) if choice.elements.iter().any(|e| e.has(focus)) => {
                vec![focus.clone()]
            }
            _ => Vec::new(),
        };
        // A group with a key is only there if something matches.
        let nothing = (!keys.is_empty()).then(|| Choice {
            elements: vec![Element::absence(choice.elements.clone()).here()],
            node: number(0).node,
        });
        let variable = self.fresh();
        let group = Group {
            keys,
            pattern: choice.elements,
            aggregates: vec![AggregateAssignment {
                position: Position::START,
                variable: variable.clone(),
                call: AggregateCall {
                    function: AggregateFunction::Count,
                    // A path with several steps can lead to a node in several ways.
                    distinct: true,
                    argument: AggregateArgument::Variable(counted),
                },
            }],
        };
        let some = Choice {
            elements: vec![Element::Group(group).here()],
            node: TermPattern::Variable(variable),
        };
        Ok(std::iter::once(some).chain(nothing).collect())
    }

    /// When the nodes are exactly `true`.
    fn truth(&mut self, condition: &Expression) -> Evaluated<Truth> {
        if let Some(constants) = Self::constants(condition) {
            let is_true = Term::Literal(Self::boolean(true));
            return Ok(Truth::known(constants == [&is_true]));
        }
        let input = match condition.form() {
            Form::Distinct(inner) => return self.truth(inner),
            Form::Exists(input) => input,
            _ => return self.unsupported(v::IF),
        };
        if let Some(length) = Self::length(input) {
            // It fails if a part does.
            self.nodes(input)?;
            return Ok(Truth::known(length > 0));
        }
        let choices = self.nodes(input)?;
        let holds: Vec<_> = choices.into_iter().map(|choice| choice.elements).collect();
        if holds.iter().any(Vec::is_empty) {
            return Ok(Truth::known(true));
        }
        if !holds.iter().flatten().all(RuleElement::is_plain) {
            return self.unsupported(v::EXISTS);
        }
        let absent = holds.iter().cloned().map(Element::absence);
        Ok(Truth {
            fails: Some(absent.map(Element::here).collect()),
            holds,
        })
    }
}
impl Truth {
    fn known(holds: bool) -> Self {
        Self {
            holds: holds.then(Vec::new).into_iter().collect(),
            fails: (!holds).then(Vec::new),
        }
    }
}
impl Choice {
    /// A node that is always there.
    pub const fn of(node: TermPattern) -> Self {
        Self {
            elements: Vec::new(),
            node,
        }
    }
}
impl Element {
    /// In no text.
    pub(super) const fn here(self) -> RuleElement {
        RuleElement {
            position: Position::START,
            element: self,
        }
    }
    const fn absence(body: Vec<RuleElement>) -> Self {
        Self::Not(Negation {
            graph: MatchedGraph::Everything,
            body,
        })
    }
}
impl RuleElement {
    /// Whether it can be inside a `NOT` or `GROUP`: the engine has no absence of an absence or
    /// of a number.
    const fn is_plain(&self) -> bool {
        matches!(self.element, Element::Triple(_) | Element::Target(_))
    }
    /// Whether it is a pattern with this variable.
    fn has(&self, wanted: &Variable) -> bool {
        let mut has = false;
        let mut look = |variable: &Variable| has |= variable == wanted;
        match &self.element {
            Element::Triple(pattern) => pattern.visit_variables(&mut look),
            Element::Target(target) => target.pattern.visit_variables(&mut look),
            _ => {}
        }
        has
    }
}
