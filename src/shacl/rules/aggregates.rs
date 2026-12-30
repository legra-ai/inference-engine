//! The sum of the nodes of an expression, and the smallest and largest one.
use super::{
    choice::Choice,
    errors::Outcome,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::{
    EvaluationFailure, UnsupportedCase, expression::Expression, operation::Operation,
};
use crate::shacl::{rules::checks::PartName, vocabulary as v};
use crate::sparql_rl::{
    AggregateFunction, Assignment, BuiltInCall, BuiltInFunction, Combined, Element,
    Expression as Calculation, Position, Source, TermPattern, Variable,
};
use shacl_structural_model::{Aggregate, SparqlFunction};

impl AggregateFunction {
    pub(super) const fn property(self) -> &'static str {
        match self {
            Self::Count => v::COUNT,
            Self::Sum => v::SUM,
            Self::Min => v::MIN,
            Self::Max => v::MAX,
        }
    }
}
impl From<Aggregate> for AggregateFunction {
    fn from(aggregate: Aggregate) -> Self {
        match aggregate {
            Aggregate::Count => Self::Count,
            Aggregate::Sum => Self::Sum,
            Aggregate::Min => Self::Min,
            Aggregate::Max => Self::Max,
        }
    }
}
impl Evaluation<'_> {
    /// `MIN` or `MAX`. It does not matter how often a node is in the list, and without one there is
    /// none.
    pub(super) fn extreme(
        &mut self,
        function: AggregateFunction,
        input: &Expression,
    ) -> Evaluated<Vec<Choice>> {
        let nodes = self.nodes(input)?;
        // One node is the smallest one itself, also if it is a new term.
        if nodes.is_empty() || self.is_one_at_most(input) {
            return Ok(nodes);
        }
        let (element, variable) = self.combined(function, nodes)?;
        Ok(vec![Choice {
            elements: vec![element.here()],
            node: TermPattern::Variable(variable),
        }])
    }
    /// The smallest or largest node as an argument of a function that handles errors. None is an
    /// error.
    pub(super) fn only_extreme(
        &mut self,
        function: AggregateFunction,
        expression: &Expression,
        input: &Expression,
    ) -> Evaluated<Vec<Outcome>> {
        if self.is_one_at_most(input) {
            return self.outcomes(input);
        }
        let property = function.property();
        let choices = self.without_failures(property, |one| one.nodes(expression))?;
        let choices = choices.unwrap_or_default();
        let mut all = Vec::with_capacity(2);
        if !choices.iter().any(|choice| choice.presence().is_empty()) {
            all.push(Outcome::error(self.none_of(property, &choices)?));
        }
        let known = choices.into_iter();
        all.extend(known.map(|choice| Outcome::of(choice.elements, choice.node)));
        Ok(all)
    }
    /// `SUM`, for the whole list. Each part of it has its nodes once, so the parts are added.
    pub(super) fn sum(&mut self, input: &Expression) -> Evaluated<Vec<Choice>> {
        let part = PartName::Known(v::SUM);
        let zero = TermPattern::Literal(Self::literal("0".to_owned(), v::XSD_INTEGER));
        let plus = Operation::of(SparqlFunction::Plus).expect("an expression can add");
        // bounded: by the size of one expression, as the other ones.
        let mut elements = Vec::new();
        let mut sum = Calculation::from(zero.clone());
        let mut has_constants = false;
        for mut nodes in self.parts(input)? {
            let is_constant = matches!(&nodes[..], [only] if only.is_constant());
            has_constants |= is_constant;
            if !is_constant {
                for choice in &nodes {
                    let is_number = Calculation::BuiltIn(BuiltInCall {
                        function: BuiltInFunction::IsNumeric,
                        arguments: vec![choice.node.clone().into()],
                        base: None,
                    });
                    let other = Element::Filter(is_number.negated()).here();
                    let failing = [&choice.elements[..], &[other]].concat();
                    self.fails(failing, &part, EvaluationFailure::NoNumber)?;
                }
            }
            let added = match &nodes[..] {
                [] => continue,
                // It is there once, for every graph and focus node.
                [only] if only.presence().is_empty() => {
                    elements.extend(only.elements.iter().cloned());
                    only.node.clone()
                }
                _ => {
                    // It changes no sum, and nothing else says 0 if there are no nodes.
                    nodes.push(Choice::of(zero.clone()));
                    let (element, variable) = self.combined(AggregateFunction::Sum, nodes)?;
                    elements.push(element.here());
                    TermPattern::Variable(variable)
                }
            };
            sum = plus.call(vec![sum, added.into()]);
        }
        if has_constants {
            let failing = Element::Filter(sum.clone().has_no_value()).here();
            let failing = [&elements[..], &[failing]].concat();
            self.fails(failing, &part, EvaluationFailure::NoNumber)?;
        }
        let variable = self.fresh();
        let set = Assignment {
            variable: variable.clone(),
            expression: sum,
        };
        elements.push(Element::Set(set).here());
        Ok(vec![Choice {
            elements,
            node: TermPattern::Variable(variable),
        }])
    }
    /// What gives one value for all nodes together, and the variable that gets it.
    fn combined(
        &mut self,
        function: AggregateFunction,
        nodes: Vec<Choice>,
    ) -> Evaluated<(Element, Variable)> {
        // Each rule with this value would have another term.
        let mut elements = nodes.iter().flat_map(|choice| &choice.elements);
        if elements.any(|element| self.made.contains(element)) {
            return self.unsupported_case(function.property(), UnsupportedCase::NewTerm);
        }
        let outside = self.focus.iter().chain(&self.arguments);
        let outside = outside.filter_map(|term| match term {
            TermPattern::Variable(variable) => Some(variable.clone()),
            _ => None,
        });
        let mut keys = Vec::new();
        for key in outside.chain([Self::value_node()]) {
            if !keys.contains(&key) && nodes.iter().any(|choice| choice.mentions(&key)) {
                keys.push(key);
            }
        }
        let variable = self.fresh();
        let sources = nodes
            .into_iter()
            .map(|Choice { elements, node }| Source { elements, node });
        let combined = Combined {
            position: Position::START,
            keys,
            sources: sources.collect(),
            function,
            variable: variable.clone(),
        };
        Ok((Element::Combined(combined), variable))
    }
}
