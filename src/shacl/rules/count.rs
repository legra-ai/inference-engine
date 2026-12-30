//! How many nodes an expression gives.
//!
//! The parts of a list are counted one by one, as a node can be in several of them. Whatever
//! gives each node once becomes one group, whose pattern leads to all of its nodes.
use super::{
    choice::Choice,
    evaluation::{Evaluated, Evaluation, Form},
    paths::PathEnds,
};
use crate::shacl::{
    UnsupportedCase, expression::Expression, operation::Operation, vocabulary as v,
};
use crate::sparql_rl::{
    AggregateArgument, AggregateAssignment, AggregateCall, AggregateFunction, Assignment,
    BinaryOperator, Element, Expression as Calculation, Group, Position, RuleElement, TermPattern,
    Variable,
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
/// The number of values that a variable has.
pub(super) struct Counted {
    /// The pattern that gives the number, and its variable.
    group: Group,
    pub number: Variable,
    /// Whether the pattern gives no number if there is no value.
    pub has_keys: bool,
}
impl Counted {
    pub fn into_element(self) -> RuleElement {
        Element::Group(self.group).here()
    }
    /// Give this variable the least of the values, too. That is the only one if there is one.
    pub fn with_least(&mut self, of: Variable, least: Variable) {
        self.group.aggregates.push(AggregateAssignment {
            position: Position::START,
            variable: least,
            call: AggregateCall {
                function: AggregateFunction::Min,
                distinct: false,
                argument: AggregateArgument::Variable(of),
            },
        });
    }
    /// Compare the number with 1.
    pub fn compared_to_one(&self, operator: BinaryOperator) -> Calculation {
        let one = Evaluation::literal("1".to_owned(), v::XSD_INTEGER);
        Calculation::Binary {
            operator,
            left: Box::new(Calculation::Variable(self.number.clone())),
            right: Box::new(Calculation::Literal(one)),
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
                self.path_counts(&ShaclPath::Alternative(paths), None)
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
            } => self.path_counts(path, focus_node.as_deref()),
            Form::InstancesOf(_) => {
                let nodes = self.nodes(input)?;
                match &nodes[..] {
                    [] => Ok(vec![Count::default()]),
                    [nodes] => self.group(nodes, 0),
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
    /// The number of nodes at the end of a path. All ways to its start lead to one node, so they
    /// give the same number.
    fn path_counts(
        &mut self,
        path: &ShaclPath,
        start: Option<&Expression>,
    ) -> Evaluated<Vec<Count>> {
        let starts = self.starts(start)?;
        let mut all = Vec::new();
        for start in &starts {
            let counts = self.counts_from(path, start.node.clone())?;
            self.refuse_too_many(all.len().saturating_add(counts.len()))?;
            all.extend(counts.iter().map(|count| count.under(&start.elements)));
        }
        let is_there = starts.iter().any(|start| start.presence().is_empty());
        if !is_there {
            all.push(Count::of(0, self.none_of(v::COUNT, &starts)?));
        }
        Ok(all)
    }
    fn counts_from(&mut self, path: &ShaclPath, start: TermPattern) -> Evaluated<Vec<Count>> {
        let PathEnds {
            nodes,
            can_be_empty,
        } = self.ends(path, start.clone())?;
        // Without a step, a node without statements leads to itself.
        let without = usize::from(can_be_empty);
        let Some(nodes) = nodes else {
            return Ok(vec![Count::of(without, Vec::new())]);
        };
        // The start is from outside, as an argument is.
        self.arguments.push(start);
        let counts = self.group(&nodes, without);
        self.arguments.pop();
        counts
    }
    /// The number of different nodes of a pattern, and the one without a match.
    fn group(&mut self, choice: &Choice, without: usize) -> Evaluated<Vec<Count>> {
        let TermPattern::Variable(node) = &choice.node else {
            unreachable!("a pattern gives the nodes");
        };
        let absence = self.none_of(v::COUNT, std::slice::from_ref(choice))?;
        let counted = self.counted(choice.elements.clone(), node.clone());
        // Without a key there is always a group, which says 0 if nothing matches.
        let has_match = Element::Filter(counted.compared_to_one(BinaryOperator::GreaterOrEqual));
        let has_keys = counted.has_keys;
        let mut some = Count {
            known: 0,
            more: vec![counted.number.clone()],
            elements: vec![counted.into_element()],
        };
        if !has_keys {
            if without == 0 {
                return Ok(vec![some]);
            }
            some.elements.push(has_match.here());
        }
        Ok(vec![some, Count::of(without, absence)])
    }
    /// Count the values that a variable of plain patterns has, for each focus node.
    pub(super) fn counted(&mut self, pattern: Vec<RuleElement>, variable: Variable) -> Counted {
        let keys = self.keys(&pattern);
        let number = self.fresh();
        Counted {
            has_keys: !keys.is_empty(),
            group: Group {
                keys,
                pattern,
                aggregates: vec![AggregateAssignment {
                    position: Position::START,
                    variable: number.clone(),
                    call: AggregateCall {
                        function: AggregateFunction::Count,
                        // A path with several steps can lead to a node in several ways.
                        distinct: true,
                        argument: AggregateArgument::Variable(variable),
                    },
                }],
            },
            number,
        }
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
