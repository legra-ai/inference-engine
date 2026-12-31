use super::conjunction::Conjunction;
use super::negation::ElementVariables;
use super::rule::{RuleLowering, Step};
use super::symbols::SolutionVariable;
use crate::sparql_rl::{AggregateAssignment, Group, MatchedGraph};
use crate::sparql_syntax::{AggregateArgument, AggregateCall, AggregateFunction};
use datalog_structural_model::{
    AggregateBinding, AggregateBody, AggregateComputation, AggregateGrouping, AggregateMode,
    AggregateMultiplicity, Aggregator, BindExpr, EmptyGroupPolicy, GroupKeys, Literal, Rule, Term,
    VariableSymbol,
};

impl RuleLowering {
    pub fn group(
        &mut self,
        group: &Group,
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        let mut names = ElementVariables::of(&group.pattern);
        for aggregate in &group.aggregates {
            let argument = aggregate.call.argument.variable();
            names.all.extend(argument.map(Into::into));
        }
        let keys: Vec<VariableSymbol> = group.keys.iter().map(Into::into).collect();
        let is_read = |key: &&VariableSymbol| {
            body.is_bound(key) && names.all.contains(*key) && !names.matched.contains(*key)
        };
        let read: Vec<_> = keys.iter().filter(is_read).cloned().collect();
        let mut inner = Conjunction::default();
        if !read.is_empty() {
            // A filter, assignment or aggregate reads a key that only the outside gives a value.
            // Each value has to come once, or the aggregates would count it more often.
            let solutions = self.solutions(body);
            let values = self.own_atom("keys", &read);
            let values_of = vec![Literal::Positive(solutions)];
            self.rules.push(Rule::new(values.clone(), values_of));
            inner.matches(values, || self.fresh());
        }
        if Conjunction::has_path(&group.pattern) {
            inner.starts_in(body, Some(&keys));
        }
        self.sequence(&group.pattern, graph, &mut inner)?;
        // A key that the pattern does not mention has the same groups for each value.
        let mentioned = |key: &&VariableSymbol| inner.is_bound(key);
        let mentioned: Vec<_> = keys.iter().filter(mentioned).cloned().collect();
        let grouping = match GroupKeys::try_new(mentioned) {
            Ok(keys) => AggregateGrouping::Keys(keys),
            Err(_) => AggregateGrouping::Global {
                // Without BY there is a group even if nothing matches.
                empty: if keys.is_empty() {
                    EmptyGroupPolicy::Emit
                } else {
                    EmptyGroupPolicy::Omit
                },
            },
        };
        let of_solution = inner.variables().iter().filter(|one| one.is_of_solution());
        let of_solution: Vec<_> = of_solution.cloned().collect();
        let has_others = of_solution.len() < inner.variables().len();
        let (of_rows, others): (Vec<_>, Vec<_>) = (group.aggregates.iter())
            .partition(|aggregate| has_others && aggregate.call.is_of_distinct_solutions());
        if !of_rows.is_empty() {
            // Rows that differ only in the predicate of a step are one solution.
            let rows = self.own_atom("rows", &of_solution);
            let rows_of = Rule::new(rows.clone(), inner.literals.clone());
            self.rules.push(rows_of);
            let rows = vec![Literal::Positive(rows)];
            let counted = AggregateBody::over(rows, grouping.clone(), &of_rows);
            body.literals.push(Literal::Aggregate(counted));
        }
        if !others.is_empty() || of_rows.is_empty() {
            let calculated = AggregateBody::over(inner.literals, grouping, &others);
            body.literals.push(Literal::Aggregate(calculated));
        }
        for key in keys {
            body.bind(key);
        }
        for aggregate in &group.aggregates {
            body.bind_calculated((&aggregate.variable).into());
        }
        Ok(())
    }
}
/// Aggregates over the solutions of a body.
trait Aggregates {
    fn over(body: Vec<Literal>, grouping: AggregateGrouping, all: &[&AggregateAssignment]) -> Self;
}
impl Aggregates for AggregateBody {
    fn over(body: Vec<Literal>, grouping: AggregateGrouping, all: &[&AggregateAssignment]) -> Self {
        let bindings = all.iter().map(|aggregate| AggregateBinding {
            result_var: (&aggregate.variable).into(),
            computation: aggregate.call.computation(),
            mode: AggregateMode::Stable,
        });
        Self {
            bindings: bindings.collect(),
            grouping,
            inner_body: body,
        }
    }
}
impl AggregateCall {
    /// `COUNT(DISTINCT *)`
    const fn is_of_distinct_solutions(&self) -> bool {
        self.distinct && matches!(self.argument, AggregateArgument::Solutions)
    }
    fn computation(&self) -> AggregateComputation {
        let argument = match &self.argument {
            AggregateArgument::Solutions => {
                return AggregateComputation::CountRows {
                    multiplicity: if self.distinct {
                        AggregateMultiplicity::Distinct
                    } else {
                        AggregateMultiplicity::All
                    },
                };
            }
            AggregateArgument::Variable(variable) => variable,
        };
        self.computation_over(argument.into())
    }
    /// The same with the values of another variable.
    pub(super) fn computation_over(&self, argument: VariableSymbol) -> AggregateComputation {
        AggregateComputation::Fold {
            aggregator: match self.function {
                AggregateFunction::Count if self.distinct => Aggregator::CountDistinct,
                AggregateFunction::Count => Aggregator::CountAll,
                AggregateFunction::Min => Aggregator::MinAll,
                AggregateFunction::Max => Aggregator::MaxAll,
                AggregateFunction::Sum => Aggregator::SumAll,
            },
            input: BindExpr::Term(Term::Variable(argument)),
        }
    }
}
