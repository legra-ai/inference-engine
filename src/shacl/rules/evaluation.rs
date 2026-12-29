//! What a node expression gives, as patterns of a rule.
//!
//! An expression gives a list of nodes, and a triple rule only needs to know which ones. So
//! each expression becomes some `Choice`s, and its nodes are those of all choices together.
use super::{
    checks::{Check, PartName},
    choice::Choice,
};
use crate::shacl::{
    EvaluationFailure, ShapeError, ShapeProblem, expression::Expression, functions::Known,
    values::Values, vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, AggregateAssignment, AggregateCall, AggregateFunction, Element, Group,
    Position, PredicatePattern, RuleElement, TermPattern, TriplePattern, Variable,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Subject, Term, Triple};
use shacl_structural_model::{Aggregate, ExpressionForm};
use std::collections::HashSet;

pub(super) type Evaluated<T> = Result<T, ShapeError>;
pub(super) type Form = ExpressionForm<Term>;

/// Translates the expressions of one rule, for one focus node.
pub(super) struct Evaluation<'g> {
    pub rule: Values<'g>,
    /// The focus node, or the variable that has it. A global rule has none.
    pub focus: Option<TermPattern>,
    /// More choices than this are too many.
    pub most: usize,
    /// How many variables have a name.
    pub names: usize,
    /// When an expression fails.
    // bounded: `Evaluation::most`.
    pub checks: Vec<Check>,
    /// Whether the checks of what is translated now are there already.
    pub is_checked: bool,
    pub known: &'g Known<'g>,
    /// Those of the function whose body it is now.
    // bounded: by the size of one expression.
    pub arguments: Vec<TermPattern>,
    /// The variables that are an argument of any function, or a calculated start of a path.
    // bounded: `Evaluation::CALLED`.
    pub bound: HashSet<Variable>,
    /// How many parts the bodies of all calls had.
    pub called: usize,
    /// Whether what is translated now is only evaluated for some graphs or focus nodes.
    pub is_conditional: bool,
}
impl Evaluation<'_> {
    pub fn nodes(&mut self, expression: &Expression) -> Evaluated<Vec<Choice>> {
        if let Some(constants) = self.constants(expression) {
            let choices = constants.iter().map(|term| self.constant(term));
            return choices.collect();
        }
        match expression.form() {
            Form::Var(name) if name.is_focus_node() => self.start(),
            // The reader leaves no other one than that of the value node.
            Form::Var(_) => Ok(vec![Choice::of(TermPattern::Variable(Self::value_node()))]),
            Form::PathValues {
                path, focus_node, ..
            } => self.path_values(path, focus_node.as_deref()),
            Form::InstancesOf(classes) => self.instances(classes),
            Form::Distinct(inner) => self.nodes(inner),
            Form::Concat(_) | Form::If { .. } => Ok(self.parts(expression)?.concat()),
            Form::Aggregate { input, .. } => self.count(input),
            Form::Sparql {
                function,
                arguments,
            } => self.function(*function, arguments),
            Form::CustomList {
                function,
                arguments,
            } => self.call(function, arguments),
            Form::Arg(key) => {
                let argument = self.argument(key).cloned();
                Ok(argument.map(Choice::of).into_iter().collect())
            }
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
            _ => unreachable!("the reader refuses all other expressions"),
        }
    }
    /// The nodes in parts that each have a node only once. Together they are the whole list,
    /// in which a node can be more often.
    pub fn parts(&mut self, expression: &Expression) -> Evaluated<Vec<Vec<Choice>>> {
        if let Some(constants) = self.constants(expression) {
            let parts = constants.iter();
            let parts = parts.map(|term| Ok(vec![self.constant(term)?]));
            return parts.collect();
        }
        match expression.form() {
            Form::Concat(members) => {
                let mut all = Vec::new();
                for member in members {
                    all.extend(self.parts(member)?);
                    self.refuse_too_many(all.iter().map(Vec::len).sum())?;
                }
                Ok(all)
            }
            Form::If {
                condition,
                branches,
            } => {
                let truth = self.truth(condition)?;
                let mut all = Vec::new();
                let mut count: usize = 0;
                let cases = [
                    (truth.holds, branches.then()),
                    (truth.fails, branches.otherwise()),
                ];
                for (conditions, branch) in cases {
                    let Some(branch) = branch else { continue };
                    let parts = self.under(&conditions, |evaluation| evaluation.parts(branch))?;
                    let nodes: usize = parts.iter().map(Vec::len).sum();
                    count = count.saturating_add(conditions.len().saturating_mul(nodes));
                    self.refuse_too_many(count)?;
                    for part in parts {
                        let under = conditions.iter().flat_map(|condition| {
                            part.iter().map(|choice| Choice {
                                elements: [&condition[..], &choice.elements].concat(),
                                node: choice.node.clone(),
                            })
                        });
                        all.push(under.collect());
                    }
                }
                Ok(all)
            }
            _ => Ok(vec![self.nodes(expression)?]),
        }
    }
    /// The nodes, if they are the same for every graph and focus node.
    pub(super) fn constants(&self, expression: &Expression) -> Option<Vec<Term>> {
        match expression.form() {
            Form::Constant(term) => Some(vec![term.clone()]),
            Form::Empty => Some(Vec::new()),
            Form::List(members) => Some(members.iter().cloned().collect()),
            Form::Arg(key) => match self.argument(key) {
                Some(_) => Some(vec![self.constant_argument(key)?]),
                None => Some(Vec::new()),
            },
            Form::Distinct(inner) => {
                let mut nodes = self.constants(inner)?;
                let mut seen = HashSet::new();
                nodes.retain(|node| seen.insert(node.clone()));
                Some(nodes)
            }
            Form::Concat(members) => {
                let members = members.iter().map(|member| self.constants(member));
                Some(members.collect::<Option<Vec<_>>>()?.concat())
            }
            _ => None,
        }
    }
    /// How many nodes there are, if that is the same for every graph and focus node.
    pub(super) fn length(&self, expression: &Expression) -> Option<usize> {
        if let Some(constants) = self.constants(expression) {
            return Some(constants.len());
        }
        match expression.form() {
            Form::Var(_) | Form::Exists(_) | Form::Arg(_) => Some(1),
            Form::Aggregate {
                aggregate: Aggregate::Count,
                ..
            } => Some(1),
            Form::Distinct(inner) => self.length(inner).filter(|length| *length < 2),
            Form::Concat(members) => members.iter().map(|member| self.length(member)).sum(),
            _ => None,
        }
    }
    pub(super) fn unsupported<T>(&self, property: &str) -> Evaluated<T> {
        Err(self.rule.error(property, ShapeProblem::Unsupported))
    }
    pub(super) fn failure(&self, property: &str, failure: EvaluationFailure) -> ShapeError {
        self.rule.error(property, ShapeProblem::Failure(failure))
    }
    pub fn refuse_too_many(&self, choices: usize) -> Evaluated<()> {
        if choices > self.most {
            let problem = ShapeProblem::TooManyRules(self.most);
            return Err(self.rule.error(v::OBJECT, problem));
        }
        Ok(())
    }
    pub(super) fn focus(&self) -> Evaluated<TermPattern> {
        let failure = || self.failure(v::VAR, EvaluationFailure::NoFocusNode);
        self.focus.clone().ok_or_else(failure)
    }
    /// The focus node, as the only node.
    pub(super) fn start(&mut self) -> Evaluated<Vec<Choice>> {
        match &self.focus {
            Some(focus) => Ok(vec![Choice::of(focus.clone())]),
            None => self.failing(PartName::Known(v::VAR), EvaluationFailure::NoFocusNode),
        }
    }
    /// The variable that has the value node, where there is one.
    pub(super) fn value_node() -> Variable {
        Variable::new(v::VALUE_NAME.to_owned())
    }
    pub(super) fn fresh(&mut self) -> Variable {
        self.names += 1;
        Variable::new(format!("node {}", self.names))
    }
    pub(super) fn boolean(value: bool) -> Literal {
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

    /// The number of nodes that an expression gives.
    fn count(&mut self, input: &Expression) -> Evaluated<Vec<Choice>> {
        let number = |count: usize| {
            let count = Self::literal(count.to_string(), v::XSD_INTEGER);
            Choice::of(TermPattern::Literal(count))
        };
        if let Some(length) = self.length(input) {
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
        let focus = match &self.focus {
            Some(TermPattern::Variable(focus)) => Some(focus.clone()),
            _ => None,
        };
        self.refuse_new_starts(&choice.elements)?;
        let arguments = self.arguments.iter().filter_map(|argument| match argument {
            TermPattern::Variable(variable) => Some(variable.clone()),
            _ => None,
        });
        let keys = focus
            .into_iter()
            .chain([Self::value_node()])
            .chain(arguments);
        let keys = keys.filter(|key| choice.elements.iter().any(|element| element.has(key)));
        let mut keys: Vec<_> = keys.collect();
        keys.dedup();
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
}
