//! What a node expression gives, as patterns of a rule.
//!
//! An expression gives a list of nodes, and a triple rule only needs to know which ones. So
//! each expression becomes some `Choice`s, and its nodes are those of all choices together.
use super::{
    calls::Calls,
    checks::{Check, PartName},
    choice::Choice,
};
use crate::shacl::{
    EvaluationFailure, ShapeError, ShapeProblem, UnsupportedCase, expression::Expression,
    functions::Known, values::Values, vocabulary as v,
};
use crate::sparql_rl::{PredicatePattern, RuleElement, TermPattern, TriplePattern, Variable};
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
    /// The calls of functions of the shapes graph so far.
    pub calls: Calls,
    /// Whether what is translated now is only evaluated for some graphs or focus nodes.
    pub is_conditional: bool,
    /// What gives a variable a new term.
    // bounded: by the size of one expression, as the bodies of functions.
    pub made: Vec<RuleElement>,
    /// The place in `made` of the next new term, if what is translated now was translated before.
    pub again: Option<usize>,
}
impl<'g> Evaluation<'g> {
    pub fn new(
        rule: Values<'g>,
        known: &'g Known<'g>,
        focus: Option<TermPattern>,
        most: usize,
    ) -> Self {
        Self {
            rule,
            focus,
            most,
            names: 0,
            checks: Vec::new(),
            is_checked: false,
            known,
            arguments: Vec::new(),
            bound: HashSet::new(),
            calls: Calls::default(),
            is_conditional: false,
            made: Vec::new(),
            again: None,
        }
    }
}
impl Evaluation<'_> {
    /// The patterns of a case, with the new terms first.
    ///
    /// The engine makes a new term for each match of what stands before it. An expression is
    /// evaluated once for a focus node, however many ways lead to a condition in it. All cases
    /// have the same terms at the same places, so two of them are never one.
    pub fn ordered<'e>(
        &self,
        parts: impl IntoIterator<Item = &'e RuleElement>,
    ) -> Vec<RuleElement> {
        let parts: Vec<_> = parts.into_iter().collect();
        let last = self.made.iter().rposition(|term| parts.contains(&term));
        let made = &self.made[..last.map_or(0, |last| last + 1)];
        let parts = parts.into_iter().filter(|part| !made.contains(part));
        made.iter().chain(parts).cloned().collect()
    }
    /// The place in `made` of the next new term.
    pub fn place(&self) -> usize {
        self.again.unwrap_or(self.made.len())
    }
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
            Form::Aggregate { aggregate, input } => match aggregate {
                Aggregate::Count => self.count(input),
                Aggregate::Sum => self.sum(input),
                Aggregate::Min | Aggregate::Max => self.extreme((*aggregate).into(), input),
            },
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
            // These always have a result, or fail. The others need a node of each argument.
            Form::Sparql {
                function,
                arguments,
            } => {
                let mut lengths = arguments.iter().map(|argument| self.length(argument));
                let is_one =
                    Self::handles_errors(*function) || lengths.all(|length| length == Some(1));
                is_one.then_some(1)
            }
            Form::Aggregate {
                aggregate: Aggregate::Count | Aggregate::Sum,
                ..
            } => Some(1),
            // There is a smallest and a largest one if there is any.
            Form::Aggregate { input, .. } => self.length(input).map(|length| length.min(1)),
            Form::Distinct(inner) => self.length(inner).filter(|length| *length < 2),
            Form::Concat(members) => members.iter().map(|member| self.length(member)).sum(),
            _ => None,
        }
    }
    pub(super) fn unsupported<T>(&self, property: &str) -> Evaluated<T> {
        Err(self.rule.error(property, ShapeProblem::Unsupported))
    }
    pub(super) fn unsupported_case<T>(
        &self,
        property: &str,
        case: UnsupportedCase,
    ) -> Evaluated<T> {
        Err(self
            .rule
            .error(property, ShapeProblem::UnsupportedCase(case)))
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
    pub(super) fn literal(text: String, datatype: &'static str) -> Literal {
        let literal = Literal::typed(text, Iri::<String>::known(datatype));
        literal.expect("the datatype needs no language")
    }
    pub(super) fn constant(&self, term: &Term) -> Evaluated<Choice> {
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
}
