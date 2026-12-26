use super::conjunction::Conjunction;
use super::negation::ElementVariables;
use super::rule::{RuleLowering, Step};
use crate::sparql_rl::{Group, MatchedGraph};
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
        let bindings = group.aggregates.iter().map(|aggregate| AggregateBinding {
            result_var: (&aggregate.variable).into(),
            computation: aggregate.call.computation(),
            mode: AggregateMode::Stable,
        });
        body.literals.push(Literal::Aggregate(AggregateBody {
            bindings: bindings.collect(),
            grouping,
            inner_body: inner.literals,
        }));
        for key in keys {
            body.bind(key);
        }
        for aggregate in &group.aggregates {
            body.bind_calculated((&aggregate.variable).into());
        }
        Ok(())
    }
}
impl AggregateCall {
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
        AggregateComputation::Fold {
            aggregator: match self.function {
                AggregateFunction::Count if self.distinct => Aggregator::CountDistinct,
                AggregateFunction::Count => Aggregator::CountAll,
                AggregateFunction::Min => Aggregator::MinAll,
                AggregateFunction::Max => Aggregator::MaxAll,
                AggregateFunction::Sum => Aggregator::SumAll,
            },
            input: BindExpr::Term(Term::Variable(argument.into())),
        }
    }
}
