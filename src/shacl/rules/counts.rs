//! How many nodes an expression gives.
//!
//! The parts of a list are counted one by one, as a node can be in several of them. Whatever
//! gives each node once becomes one group, whose pattern leads to all of its nodes.
use super::{
    choice::Choice,
    evaluation::{Evaluated, Evaluation, Form},
};
use crate::shacl::{
    UnsupportedCase, expression::Expression, operation::Operation, vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, AggregateAssignment, AggregateCall, AggregateFunction, Assignment, Element,
    Expression as Calculation, Group, Position, RuleElement, TermPattern, Variable,
};
use rdf_structural_model::Term;
use shacl_structural_model::{ShaclPath, SparqlFunction};
use std::collections::HashSet;

/// A number of nodes, for the cases in which a pattern matches. If several do, all say the same.
#[derive(Clone, Default)]
struct Count {
    // bounded: by the size of one expression, as the other one.
    elements: Vec<RuleElement>,
    known: usize,
    /// Variables with more nodes to add.
    more: Vec<Variable>,
}
impl Count {
    fn of(known: usize, elements: Vec<RuleElement>) -> Self {
        Self {
            elements,
            known,
            more: Vec::new(),
        }
    }
    /// The number of both together.
    fn and(&self, other: &Self) -> Self {
        Self {
            elements: [&self.elements[..], &other.elements].concat(),
            known: self.known.saturating_add(other.known),
            more: [&self.more[..], &other.more].concat(),
        }
    }
    fn under(&self, condition: &[RuleElement]) -> Self {
        Self {
            elements: [condition, &self.elements].concat(),
            ..self.clone()
        }
    }
}
impl Evaluation<'_> {
    /// The number of nodes that an expression gives.
    pub(super) fn count(&mut self, input: &Expression) -> Evaluated<Vec<Choice>> {
        let counts = self.counts(input, false)?;
        Ok(counts.into_iter().map(|count| self.number(count)).collect())
    }
    fn number(&mut self, count: Count) -> Choice {
        let Count {
            mut elements,
            known,
            more,
        } = count;
        let literal = Self::literal(known.to_string(), v::XSD_INTEGER);
        let known = (known > 0 || more.is_empty()).then_some(TermPattern::Literal(literal));
        let mut parts = more.into_iter().map(TermPattern::Variable).chain(known);
        let first = parts.next().expect("without a variable it is known");
        let plus = Operation::of(SparqlFunction::Plus).expect("an expression can add");
        let mut parts = parts.peekable();
        if parts.peek().is_none() {
            return Choice {
                elements,
                node: first,
            };
        }
        let sum = parts.fold(Calculation::from(first), |sum, part| {
            plus.call(vec![sum, part.into()])
        });
        let variable = self.fresh();
        elements.push(
            Element::Set(Assignment {
                variable: variable.clone(),
                expression: sum,
            })
            .here(),
        );
        Choice {
            elements,
            node: TermPattern::Variable(variable),
        }
    }
    /// The number for each case. In a set, each node counts once.
    fn counts(&mut self, input: &Expression, is_set: bool) -> Evaluated<Vec<Count>> {
        let known = match self.constants(input) {
            Some(nodes) if is_set => Some(nodes.iter().collect::<HashSet<&Term>>().len()),
            _ => self.length(input).filter(|length| !is_set || *length < 2),
        };
        if let Some(known) = known {
            // It fails if a part does.
            self.nodes(input)?;
            return Ok(vec![Count::of(known, Vec::new())]);
        }
        match input.form() {
            Form::Distinct(inner) => self.counts(inner, true),
            Form::Concat(members) if !is_set || members.len() == 1 => {
                let mut all = vec![Count::default()];
                for member in members {
                    let counts = self.counts(member, is_set)?;
                    self.refuse_too_many(all.len().saturating_mul(counts.len()))?;
                    let sums = all
                        .iter()
                        .flat_map(|one| counts.iter().map(|other| one.and(other)));
                    all = sums.collect();
                }
                Ok(all)
            }
            Form::Concat(members) => {
                // From one start, all these paths are one path.
                let mut paths = Vec::with_capacity(members.len());
                for member in members {
                    let Form::PathValues {
                        path,
                        focus_node: None,
                        ..
                    } = member.form()
                    else {
                        return self.unsupported_case(v::COUNT, UnsupportedCase::MixedSet);
                    };
                    paths.push(path.clone());
                }
                let ends = self.whole_path(&ShaclPath::Alternative(paths), None)?;
                self.groups(ends)
            }
            Form::If {
                condition,
                branches,
            } => {
                let [holds, fails] = self.cases(condition)?;
                let mut all = Vec::new();
                for (conditions, branch) in
                    [(holds, branches.then()), (fails, branches.otherwise())]
                {
                    if conditions.is_empty() {
                        continue;
                    }
                    let counts = self.under(&conditions, |evaluation| match branch {
                        Some(branch) => evaluation.counts(branch, is_set),
                        None => Ok(vec![Count::default()]),
                    })?;
                    let more = conditions.len().saturating_mul(counts.len());
                    self.refuse_too_many(all.len().saturating_add(more))?;
                    for condition in &conditions {
                        all.extend(counts.iter().map(|count| count.under(condition)));
                    }
                }
                Ok(all)
            }
            Form::PathValues {
                path, focus_node, ..
            } => {
                let ends = self.whole_path(path, focus_node.as_deref())?;
                self.groups(ends)
            }
            Form::InstancesOf(_) => {
                let nodes = self.nodes(input)?;
                match nodes.len() {
                    0 | 1 => self.groups(nodes),
                    // An instance of two classes would count twice.
                    _ => self.unsupported_case(v::COUNT, UnsupportedCase::SeveralClasses),
                }
            }
            _ if self.is_one_at_most(input) => {
                let nodes = self.nodes(input)?;
                let some: Vec<_> = nodes.iter().map(Choice::presence).collect();
                if some.iter().any(Vec::is_empty) {
                    return Ok(vec![Count::of(1, Vec::new())]);
                }
                let none = Count::of(0, self.none_of(v::COUNT, &nodes)?);
                let some = some.into_iter().map(|elements| Count::of(1, elements));
                Ok(some.chain([none]).collect())
            }
            _ => self.unsupported_case(v::COUNT, UnsupportedCase::Calculated),
        }
    }
    /// The number of different nodes. If several choices give some, each gives all of them.
    fn groups(&mut self, choices: Vec<Choice>) -> Evaluated<Vec<Count>> {
        let mut counts = Vec::with_capacity(choices.len() + 1);
        let is_single = choices.len() < 2;
        let mut is_always_there = false;
        for choice in &choices {
            let TermPattern::Variable(counted) = &choice.node else {
                return self.unsupported_case(v::COUNT, UnsupportedCase::Calculated);
            };
            if !choice.elements.iter().all(RuleElement::is_plain) {
                return self.unsupported_case(v::COUNT, UnsupportedCase::Calculated);
            }
            self.refuse_new_starts(&choice.elements)?;
            let keys = self.keys(&choice.elements);
            // Without a key there is always a group, which says 0 if nothing matches.
            is_always_there |= keys.is_empty();
            if keys.is_empty() && !is_single {
                return self.unsupported_case(v::COUNT, UnsupportedCase::Calculated);
            }
            let variable = self.fresh();
            let group = Group {
                keys,
                pattern: choice.elements.clone(),
                aggregates: vec![AggregateAssignment {
                    position: Position::START,
                    variable: variable.clone(),
                    call: AggregateCall {
                        function: AggregateFunction::Count,
                        // A path with several steps can lead to a node in several ways.
                        distinct: true,
                        argument: AggregateArgument::Variable(counted.clone()),
                    },
                }],
            };
            counts.push(Count {
                elements: vec![Element::Group(group).here()],
                known: 0,
                more: vec![variable],
            });
        }
        if !is_always_there {
            counts.push(Count::of(0, self.none_of(v::COUNT, &choices)?));
        }
        Ok(counts)
    }
    /// What a pattern has a value for from outside: the nodes that it is about.
    fn keys(&self, elements: &[RuleElement]) -> Vec<Variable> {
        let known = self.focus.iter().chain(&self.arguments);
        let known = known.filter_map(|term| match term {
            TermPattern::Variable(variable) => Some(variable.clone()),
            _ => None,
        });
        let mut keys = Vec::new();
        for key in known.chain([Self::value_node()]) {
            if !keys.contains(&key) && elements.iter().any(|element| element.has(&key)) {
                keys.push(key);
            }
        }
        keys
    }
}
