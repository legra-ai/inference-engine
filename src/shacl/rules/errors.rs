//! Functions of SPARQL that can have a result although an argument has none.
//!
//! `coalesce` skips an argument that is an error, `if` ignores the branch that it does not take,
//! and `&&` and `||` can have a result with one side. For them, more than one node, no node and a
//! failure are all the same: an error of SPARQL. So an argument becomes a calculation, and the
//! engine does the rest. There is one for each case that the data can be in.
use super::{
    checks::PartName,
    choice::Choice,
    evaluation::{Evaluated, Evaluation, Form},
};
use crate::shacl::{
    EvaluationFailure, UnsupportedCase, expression::Expression, operation::Operation,
    vocabulary as v,
};
use crate::sparql_rl::{
    Assignment, BuiltInFunction, Element, Expression as Calculation, RuleElement, TermPattern,
    Variable,
};
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::SparqlFunction;

/// The value of an expression in some cases. For each focus node, exactly one value has patterns
/// that match.
#[derive(Clone)]
pub(super) struct Outcome {
    // bounded: by the size of one expression.
    pub elements: Vec<RuleElement>,
    /// `None` is an error.
    value: Option<Calculation>,
    /// Whether the value can still be an error.
    can_fail: bool,
    /// How many parts the calculation has.
    size: usize,
}
impl Outcome {
    pub fn of(elements: Vec<RuleElement>, node: TermPattern) -> Self {
        Self {
            elements,
            value: Some(node.into()),
            can_fail: false,
            size: 1,
        }
    }
    pub const fn error(elements: Vec<RuleElement>) -> Self {
        Self {
            elements,
            value: None,
            can_fail: true,
            size: 1,
        }
    }
    /// The value of a variable, or an error if the condition does not hold.
    pub fn only_if(elements: Vec<RuleElement>, condition: Calculation, value: Variable) -> Self {
        let failure = Self::failure();
        let choice = vec![condition, Calculation::Variable(value), failure];
        Self {
            elements,
            value: Some(Operation::Call(BuiltInFunction::If).call(choice)),
            can_fail: true,
            size: 6,
        }
    }
    /// An expression that is always an error.
    fn failure() -> Calculation {
        let text = Calculation::Literal(Literal::string(String::new()));
        Operation::Call(BuiltInFunction::Abs).call(vec![text])
    }
    /// The same value, if these patterns match too.
    pub fn after(&self, elements: &[RuleElement]) -> Self {
        Self {
            elements: [elements, &self.elements].concat(),
            ..self.clone()
        }
    }
    /// The value, or an expression that is always an error.
    fn calculation(&self) -> Calculation {
        self.value.clone().unwrap_or_else(Self::failure)
    }
    /// The patterns of this case, if also a condition holds.
    fn when(&self, condition: Calculation) -> Vec<RuleElement> {
        let filter = Element::Filter(condition).here();
        [&self.elements[..], &[filter]].concat()
    }
    /// The case in which it has a value, and the patterns of the other one.
    pub fn settled(self) -> (Option<Self>, Option<Vec<RuleElement>>) {
        let Some(value) = &self.value else {
            return (None, Some(self.elements));
        };
        if !self.can_fail {
            return (Some(self), None);
        }
        let is_error = value.clone().has_no_value();
        let failure = self.when(is_error.clone());
        let elements = self.when(is_error.negated());
        let value = Self {
            elements,
            can_fail: false,
            ..self
        };
        (Some(value), Some(failure))
    }
    /// The value as a node. A calculation becomes a variable with this name.
    pub fn into_choice(self, fresh: impl FnOnce() -> Variable) -> Option<Choice> {
        let mut elements = self.elements;
        let node = match self.value? {
            Calculation::Variable(variable) => TermPattern::Variable(variable),
            Calculation::Iri(iri) => TermPattern::Iri(iri),
            Calculation::Literal(literal) => TermPattern::Literal(literal),
            Calculation::Triple(triple) => TermPattern::Triple(triple),
            expression => {
                let variable = fresh();
                let set = Assignment {
                    variable: variable.clone(),
                    expression,
                };
                elements.push(Element::Set(set).here());
                TermPattern::Variable(variable)
            }
        };
        Some(Choice { elements, node })
    }
}
/// When a condition is so. Exactly one of all these patterns matches.
#[derive(Default)]
struct Decided {
    // bounded: `Evaluation::most`, as the other two.
    holds: Vec<Vec<RuleElement>>,
    fails: Vec<Vec<RuleElement>>,
    /// Its value is an error.
    failures: Vec<Vec<RuleElement>>,
}
/// What the arguments of a function can be together.
#[derive(Default)]
struct Arguments {
    // bounded: by the size of one expression, as the other one.
    elements: Vec<RuleElement>,
    values: Vec<Calculation>,
    size: usize,
}
impl Evaluation<'_> {
    pub(super) const fn handles_errors(function: SparqlFunction) -> bool {
        matches!(
            function,
            SparqlFunction::Coalesce
                | SparqlFunction::If
                | SparqlFunction::LogicalAnd
                | SparqlFunction::LogicalOr
        )
    }
    /// The result of a function that handles errors. It fails if that is an error.
    pub(super) fn with_errors(
        &mut self,
        function: SparqlFunction,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Choice>> {
        let part = PartName::from(function);
        let mut results = Vec::new();
        for outcome in self.calculated(function, arguments)? {
            let (value, failure) = outcome.settled();
            if let Some(failure) = failure {
                self.fails(failure, &part, EvaluationFailure::NoResult)?;
            }
            results.extend(value.and_then(|value| value.into_choice(|| self.fresh())));
        }
        Ok(results)
    }
    fn calculated(
        &mut self,
        function: SparqlFunction,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Outcome>> {
        match (function, arguments) {
            (SparqlFunction::Coalesce, _) => return self.first_value(arguments),
            (SparqlFunction::If, [condition, then, otherwise]) => {
                let decided = self.decided_by_value(condition)?;
                return self.branches(decided, [Some(&**then), Some(&**otherwise)]);
            }
            _ => {}
        }
        let operation = Operation::of(function);
        let operation = operation.expect("the reader refuses all others");
        self.calls.makers += usize::from(operation.makes_terms());
        if operation.makes_terms() && arguments.is_empty() {
            let Choice { elements, node } = self.new_term(operation);
            return Ok(vec![Outcome::of(elements, node)]);
        }
        let mut all = vec![Arguments::default()];
        for argument in arguments {
            let outcomes = self.outcomes(argument)?;
            self.refuse_too_many(all.len().saturating_mul(outcomes.len()))?;
            let longer = all.iter().flat_map(|before| {
                outcomes.iter().map(|outcome| Arguments {
                    elements: [&before.elements[..], &outcome.elements].concat(),
                    values: [&before.values[..], &[outcome.calculation()]].concat(),
                    size: before.size.saturating_add(outcome.size),
                })
            });
            all = longer.collect();
        }
        let results = all.into_iter().map(|arguments| {
            let size = arguments.size.saturating_mul(operation.uses());
            self.refuse_too_many(size)?;
            Ok(Outcome {
                elements: arguments.elements,
                value: Some(operation.call(arguments.values)),
                can_fail: true,
                size: size.saturating_add(1),
            })
        });
        results.collect()
    }
    /// The value of the first argument that is no error. It never looks at those after one that
    /// always has a value.
    fn first_value(&mut self, arguments: &[Box<Expression>]) -> Evaluated<Vec<Outcome>> {
        let mut found = Vec::new();
        // When all arguments so far are errors.
        let mut open = vec![Vec::new()];
        for argument in arguments {
            if open.is_empty() {
                break;
            }
            let outcomes = self.outcomes(argument)?;
            let more = open.len().saturating_mul(outcomes.len());
            self.refuse_too_many(found.len().saturating_add(more))?;
            let mut next = Vec::new();
            for before in &open {
                for outcome in &outcomes {
                    let (value, failure) = outcome.after(before).settled();
                    found.extend(value);
                    next.extend(failure);
                }
            }
            open = next;
        }
        found.extend(open.into_iter().map(Outcome::error));
        Ok(found)
    }
    /// When a condition is true for SPARQL, which every number but zero is, for example.
    fn decided_by_value(&mut self, condition: &Expression) -> Evaluated<Decided> {
        let mut decided = Decided::default();
        for known in [true, false] {
            if self.constants(condition) == Some(vec![Term::Literal(Self::boolean(known))]) {
                let cases = if known {
                    &mut decided.holds
                } else {
                    &mut decided.fails
                };
                cases.push(Vec::new());
                return Ok(decided);
            }
        }
        for outcome in self.outcomes(condition)? {
            let Some(value) = outcome.value.clone() else {
                decided.failures.push(outcome.elements);
                continue;
            };
            let is_false = value.clone().negated();
            decided.holds.push(outcome.when(value));
            decided
                .failures
                .push(outcome.when(is_false.clone().has_no_value()));
            decided.fails.push(outcome.when(is_false));
        }
        Ok(decided)
    }
    /// The value of the branch that is used. One that no graph needs is not evaluated.
    fn branches(
        &mut self,
        decided: Decided,
        [then, otherwise]: [Option<&Expression>; 2],
    ) -> Evaluated<Vec<Outcome>> {
        let failures = decided.failures.into_iter();
        let mut all: Vec<_> = failures.map(Outcome::error).collect();
        for (conditions, branch) in [(decided.holds, then), (decided.fails, otherwise)] {
            if conditions.is_empty() {
                continue;
            }
            let outcomes = match branch {
                Some(branch) => self.outcomes(branch)?,
                None => vec![Outcome::error(Vec::new())],
            };
            let more = conditions.len().saturating_mul(outcomes.len());
            self.refuse_too_many(all.len().saturating_add(more))?;
            for condition in &conditions {
                all.extend(outcomes.iter().map(|outcome| outcome.after(condition)));
            }
        }
        Ok(all)
    }
    /// The value of an argument in each case.
    pub(super) fn outcomes(&mut self, expression: &Expression) -> Evaluated<Vec<Outcome>> {
        if let Some(constants) = self.constants(expression) {
            return Ok(vec![match &constants[..] {
                [term] => Outcome::of(Vec::new(), self.constant(term)?.node),
                _ => Outcome::error(Vec::new()),
            }]);
        }
        if self.length(expression).is_some_and(|length| length > 1) {
            return Ok(vec![Outcome::error(Vec::new())]);
        }
        match expression.form() {
            Form::Sparql {
                function,
                arguments,
            } => self.calculated(*function, arguments),
            Form::CustomList {
                function,
                arguments,
            } => self.called(function, arguments),
            Form::If {
                condition,
                branches,
            } => {
                let decided = self.decided(condition)?;
                let parts = [branches.then(), branches.otherwise()];
                let parts = parts.map(|branch| branch.map(|branch| &**branch));
                self.branches(decided, parts)
            }
            Form::PathValues {
                path, focus_node, ..
            } => self.only_end(path, focus_node.as_deref()),
            Form::InstancesOf(_) => self.only_node(v::INSTANCES_OF, expression),
            Form::Distinct(inner) => match inner.form() {
                // They give each node once.
                Form::PathValues { .. } | Form::InstancesOf(_) | Form::Distinct(_) => {
                    self.outcomes(inner)
                }
                _ if self.length(inner) == Some(1) => self.outcomes(inner),
                _ => self.unsupported_case(v::DISTINCT, UnsupportedCase::ListWithErrors),
            },
            Form::Concat(_) => self.unsupported_case(v::CONCAT, UnsupportedCase::ListWithErrors),
            // The others always give one node.
            form => {
                let property = match form {
                    Form::Var(_) => v::VAR,
                    Form::Exists(_) => v::EXISTS,
                    _ => v::COUNT,
                };
                let choices = self.without_failures(property, |one| one.nodes(expression))?;
                let Some(choices) = choices else {
                    return Ok(vec![Outcome::error(Vec::new())]);
                };
                let known = choices.into_iter();
                let known = known.map(|choice| Outcome::of(choice.elements, choice.node));
                Ok(known.collect())
            }
        }
    }
    /// When the condition of a `shnex:if` is true, when it is not, and when it is an error.
    fn decided(&mut self, condition: &Expression) -> Evaluated<Decided> {
        let mut decided = Decided::default();
        // Another function can have no node, and then the condition is not true, but no error.
        if matches!(condition.form(), Form::Sparql { .. }) && self.length(condition) == Some(1) {
            for outcome in self.outcomes(condition)? {
                let yes = Calculation::Literal(Self::boolean(true));
                let (value, failure) = outcome.settled();
                decided.failures.extend(failure);
                if let Some(value) = value {
                    let is_true = Operation::Call(BuiltInFunction::SameTerm);
                    let is_true = is_true.call(vec![value.calculation(), yes]);
                    decided.holds.push(value.when(is_true.clone()));
                    decided.fails.push(value.when(is_true.negated()));
                }
            }
            return Ok(decided);
        }
        match self.without_failures(v::IF, |one| one.cases(condition))? {
            Some([holds, fails]) => (decided.holds, decided.fails) = (holds, fails),
            None => decided.failures.push(Vec::new()),
        }
        Ok(decided)
    }
    /// What a part of an argument gives. `None` if it always fails.
    pub(super) fn without_failures<T>(
        &mut self,
        property: &'static str,
        evaluate: impl FnOnce(&mut Self) -> Evaluated<T>,
    ) -> Evaluated<Option<T>> {
        let since = self.checks.len();
        let outside = (self.is_conditional, self.is_checked);
        (self.is_conditional, self.is_checked) = (true, false);
        let found = evaluate(self);
        (self.is_conditional, self.is_checked) = outside;
        let checks = self.checks.split_off(since);
        let found = found?;
        if checks.iter().any(|check| check.elements.is_empty()) {
            return Ok(None);
        }
        // The data decides whether it fails, and a pattern cannot be a value of its own.
        if !checks.is_empty() {
            return self.unsupported_case(property, UnsupportedCase::PartWithErrors);
        }
        Ok(Some(found))
    }
}
