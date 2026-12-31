//! Arguments that can have no node or several, for the functions that handle errors.
use super::{
    choice::Choice,
    errors::Outcome,
    evaluation::{Evaluated, Evaluation},
    paths::PathEnds,
};
use crate::shacl::{expression::Expression, vocabulary as v};
use crate::sparql_rl::{
    BinaryOperator, Element, Expression as Calculation, RuleElement, TermPattern,
};
use iri_rfc3987::Iri;
use shacl_structural_model::ShaclPath;

/// The nodes of some choices together.
#[derive(Clone)]
enum Nodes {
    None,
    One(TermPattern),
    Several,
}
/// When a choice has so many nodes.
struct Case {
    // bounded: by the size of one expression.
    elements: Vec<RuleElement>,
    nodes: Nodes,
}
impl Evaluation<'_> {
    /// The node of an expression that gives each node once. None and several are errors.
    pub(super) fn only_node(
        &mut self,
        property: &'static str,
        expression: &Expression,
    ) -> Evaluated<Vec<Outcome>> {
        // The number and the node have variables of their own.
        let both = self.without_failures(property, |one| {
            Ok([one.nodes(expression)?, one.nodes(expression)?])
        })?;
        let Some([counted, found]) = both else {
            return Ok(vec![Outcome::error(Vec::new())]);
        };
        if let [only] = &counted[..]
            && matches!(only.node, TermPattern::Variable(_))
            && !only.elements.is_empty()
        {
            let (absence, only) = self.only_value(property, only)?;
            return Ok(vec![Outcome::error(absence), only]);
        }
        let mut all = vec![Case {
            elements: Vec::new(),
            nodes: Nodes::None,
        }];
        for (counted, found) in counted.into_iter().zip(found) {
            let cases = self.cases_of(property, counted, found)?;
            let mut longer = Vec::new();
            for before in all {
                if matches!(before.nodes, Nodes::Several) {
                    // More nodes change nothing.
                    longer.push(before);
                    continue;
                }
                longer.extend(cases.iter().flat_map(|case| before.and(case)));
            }
            self.refuse_too_many(longer.len())?;
            all = longer;
        }
        let outcomes = all.into_iter().map(|case| match case.nodes {
            Nodes::One(node) => Outcome::of(case.elements, node),
            Nodes::None | Nodes::Several => Outcome::error(case.elements),
        });
        Ok(outcomes.collect())
    }
    /// The node to which a path leads. It is an error if the path has no start.
    pub(super) fn only_end(
        &mut self,
        path: &ShaclPath,
        start: Option<&Expression>,
    ) -> Evaluated<Vec<Outcome>> {
        let starts = match (start, &self.focus) {
            (Some(start), _) => self.outcomes(start)?,
            (None, Some(focus)) => vec![Outcome::of(Vec::new(), focus.clone())],
            (None, None) => vec![Outcome::error(Vec::new())],
        };
        let mut all = Vec::new();
        for start in starts {
            let (start, failure) = start.settled();
            all.extend(failure.map(Outcome::error));
            if let Some(Choice { elements, node }) =
                start.and_then(|start| start.into_choice(|| self.fresh()))
            {
                let ends = self.only_end_from(path, node)?;
                all.extend(ends.iter().map(|end| end.after(&elements)));
            }
            self.refuse_too_many(all.len())?;
        }
        Ok(all)
    }
    fn only_end_from(&mut self, path: &ShaclPath, start: TermPattern) -> Evaluated<Vec<Outcome>> {
        let PathEnds {
            nodes,
            can_be_empty,
        } = self.ends(path, start.clone())?;
        // Without a step, a node without statements leads to itself.
        let absent = |elements| match can_be_empty {
            true => Outcome::of(elements, start.clone()),
            false => Outcome::error(elements),
        };
        let Some(nodes) = nodes else {
            return Ok(vec![absent(Vec::new())]);
        };
        // The start is from outside, as an argument is.
        self.arguments.push(start.clone());
        let found = self.only_value(v::PATH_VALUES, &nodes);
        self.arguments.pop();
        let (absence, only) = found?;
        Ok(vec![absent(absence), only])
    }
    /// When a choice has no node, and its node otherwise. More than one is a value that is an
    /// error, and not a case of its own, as the cases of all arguments multiply.
    fn only_value(
        &mut self,
        property: &'static str,
        choice: &Choice,
    ) -> Evaluated<(Vec<RuleElement>, Outcome)> {
        let TermPattern::Variable(node) = &choice.node else {
            unreachable!("a pattern gives the node");
        };
        let absence = self.none_of(property, std::slice::from_ref(choice))?;
        let mut counted = self.counted(choice.elements.clone(), node.clone());
        let least = self.fresh();
        counted.with_least(node.clone(), least.clone());
        let compared = |operator| counted.compared_to_one(operator);
        let is_there = Element::Filter(compared(BinaryOperator::GreaterOrEqual)).here();
        let is_one = compared(BinaryOperator::Equal);
        let elements = vec![counted.into_element(), is_there];
        Ok((absence, Outcome::only_if(elements, is_one, least)))
    }
    /// When a choice has no node, one or several. Both arguments are the same choice.
    fn cases_of(
        &mut self,
        property: &'static str,
        counted: Choice,
        found: Choice,
    ) -> Evaluated<Vec<Case>> {
        let one = Nodes::One(found.node);
        if counted.elements.is_empty() {
            return Ok(vec![Case {
                elements: Vec::new(),
                nodes: one,
            }]);
        }
        let absence = Case {
            elements: self.none_of(property, std::slice::from_ref(&counted))?,
            nodes: Nodes::None,
        };
        let TermPattern::Variable(variable) = counted.node else {
            let presence = Case {
                elements: found.elements,
                nodes: one,
            };
            return Ok(vec![absence, presence]);
        };
        let counted = self.counted(counted.elements, variable);
        let [is_one, is_more] = [BinaryOperator::Equal, BinaryOperator::Greater]
            .map(|operator| Element::Filter(counted.compared_to_one(operator)).here());
        let group = counted.into_element();
        Ok(vec![
            absence,
            Case {
                elements: [vec![group.clone(), is_one], found.elements].concat(),
                nodes: one,
            },
            Case {
                elements: vec![group, is_more],
                nodes: Nodes::Several,
            },
        ])
    }
    /// The result of a function of the shapes graph. An argument that is an error, or that has
    /// no node, makes it an error.
    pub(super) fn called(
        &mut self,
        function: &Iri<String>,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Outcome>> {
        let known = self.known;
        let body = known.body(function);
        let mut failed = Vec::new();
        let mut calls = vec![(Vec::new(), Vec::new())];
        for argument in arguments {
            let outcomes = self.outcomes(argument)?;
            let mut longer = Vec::new();
            for (elements, nodes) in &calls {
                for outcome in &outcomes {
                    let (value, failure) = outcome.after(elements).settled();
                    failed.extend(failure.map(Outcome::error));
                    let choice = value.and_then(|value| value.into_choice(|| self.fresh()));
                    let call = choice.map(|one| (one.elements, [&nodes[..], &[one.node]].concat()));
                    longer.extend(call);
                }
            }
            self.refuse_too_many(longer.len().saturating_add(failed.len()))?;
            calls = longer;
        }
        let mut results = failed;
        for (elements, nodes) in calls {
            self.evaluates(function.as_str(), body)?;
            self.enter(function, &elements, &nodes)?;
            let around = std::mem::replace(&mut self.arguments, nodes);
            let outcomes = self.outcomes(body);
            self.arguments = around;
            let outcomes = outcomes?;
            self.refuse_too_many(results.len().saturating_add(outcomes.len()))?;
            results.extend(outcomes.iter().map(|outcome| outcome.after(&elements)));
        }
        Ok(results)
    }
}
impl Case {
    /// When both are so. Two choices can give the same node.
    fn and(&self, other: &Self) -> Vec<Self> {
        let elements = [&self.elements[..], &other.elements].concat();
        let (one, another) = match (&self.nodes, &other.nodes) {
            (Nodes::One(one), Nodes::One(another)) if one != another => (one, another),
            (nodes, Nodes::None) | (_, nodes) => {
                let nodes = nodes.clone();
                return vec![Self { elements, nodes }];
            }
        };
        let is_same = Evaluation::same(one.clone(), another.clone());
        let with = |filter: Calculation, nodes| Self {
            elements: [&elements[..], &[Element::Filter(filter).here()]].concat(),
            nodes,
        };
        vec![
            with(is_same.clone(), Nodes::One(one.clone())),
            with(is_same.negated(), Nodes::Several),
        ]
    }
}
