//! What a rule makes of the matches of a `GROUP`.
use crate::expressions::Aggregate;
use datalog_structural_model::{
    AggregateBody, AggregateComputation, AggregateGrouping, AggregateMode, Aggregator, BindExpr,
    EmptyGroupPolicy, Term, VariableSymbol,
};

/// A rule with this puts its matches in groups, and concludes one row for each group. The row
/// has the keys, and then a value for each aggregate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Grouping {
    /// The variables that matches of one group have in common.
    // bounded: the variables of one finite rule, as the other lists here.
    pub keys: Vec<usize>,
    /// The variables that together make a solution. Matches that differ in others only are one.
    pub solution: Vec<usize>,
    /// What to calculate, and from which variable. `None` for a function that only counts the
    /// solutions.
    pub aggregates: Vec<(Aggregate, Option<usize>)>,
    /// Whether there is a group without any solution. Only a `GROUP` without keys has one.
    pub is_always_there: bool,
    /// Its number in the program, if a fact that comes later can change a group. The run then
    /// has to find out.
    pub watched: Option<usize>,
}
impl Grouping {
    /// How many values a row has.
    #[cfg(feature = "engine")]
    pub const fn width(&self) -> usize {
        self.keys.len() + self.aggregates.len()
    }
    /// `None` if the engine does not have one of the functions, or a kind that a newer model has.
    pub(super) fn new(
        body: &AggregateBody,
        solution: &[VariableSymbol],
        mut variable: impl FnMut(&VariableSymbol) -> usize,
    ) -> Option<Self> {
        let mut aggregates = Vec::with_capacity(body.bindings.len());
        for binding in &body.bindings {
            // The values come in the same order each time, which both of these allow.
            if binding.mode != AggregateMode::Stable && binding.mode != AggregateMode::Relaxed {
                return None;
            }
            aggregates.push(match &binding.computation {
                // Every solution comes once, so also `DISTINCT` counts each of them.
                AggregateComputation::CountRows { .. } => (Aggregate::Count, None),
                AggregateComputation::Fold { aggregator, input } => {
                    let BindExpr::Term(Term::Variable(name)) = input else {
                        return None;
                    };
                    let input = Some(variable(name));
                    match aggregator {
                        // Every variable of a solution has a value.
                        Aggregator::CountAll => (Aggregate::Count, None),
                        Aggregator::CountDistinct => (Aggregate::CountDistinct, input),
                        Aggregator::MinAll => (Aggregate::Min, input),
                        Aggregator::MaxAll => (Aggregate::Max, input),
                        Aggregator::SumAll => (Aggregate::Sum, input),
                        _ => return None,
                    }
                }
                _ => return None,
            });
        }
        let is_always_there = match &body.grouping {
            AggregateGrouping::Global { empty } if *empty == EmptyGroupPolicy::Emit => true,
            AggregateGrouping::Global { empty } if *empty == EmptyGroupPolicy::Omit => false,
            AggregateGrouping::Keys(_) => false,
            _ => return None,
        };
        Some(Self {
            keys: body.group_by().iter().map(&mut variable).collect(),
            solution: solution.iter().map(variable).collect(),
            aggregates,
            is_always_there,
            watched: None,
        })
    }
}
