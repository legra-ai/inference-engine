use super::conjunction::Conjunction;
use super::rule::{RuleLowering, Step};
use super::symbols::Atoms;
use crate::sparql_rl::{Combined, MatchedGraph};
use crate::sparql_syntax::{AggregateArgument, AggregateCall};
use datalog_structural_model::{
    AggregateBinding, AggregateBody, AggregateGrouping, AggregateMode, BindExpr, EmptyGroupPolicy,
    GroupKeys, Literal, Rule, VariableSymbol,
};

impl RuleLowering {
    /// One relation has the nodes of all sources. So a node that several of them give, or one of
    /// them in several ways, is there once.
    pub(super) fn combined(
        &mut self,
        combined: &Combined,
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        let solutions = (!body.literals.is_empty()).then(|| self.solutions(body));
        let keys = combined.keys.iter().map(VariableSymbol::from);
        let keys: Vec<_> = keys.filter(|key| body.is_bound(key)).collect();
        let node = self.fresh();
        let nodes = self.own_atom("nodes", &[&keys[..], std::slice::from_ref(&node)].concat());
        for source in &combined.sources {
            let mut inner = Conjunction::default();
            if let Some(solutions) = &solutions {
                inner.matches(solutions.clone(), || self.fresh());
            }
            self.sequence(&source.elements, graph, &mut inner)?;
            let found = Atoms::pattern(graph).term(&source.node, 0);
            let found = found.map_err(|reason| (combined.position, reason))?;
            // All sources have the same head, as the engine puts them into one group.
            inner.literals.push(Literal::Bind {
                var: node.clone(),
                expr: BindExpr::Term(found),
            });
            self.rules.push(Rule::new(nodes.clone(), inner.literals));
        }
        let call = AggregateCall {
            function: combined.function,
            distinct: false,
            argument: AggregateArgument::Variable(combined.variable.clone()),
        };
        let variable = VariableSymbol::from(&combined.variable);
        body.literals.push(Literal::Aggregate(AggregateBody {
            bindings: vec![AggregateBinding {
                result_var: variable.clone(),
                computation: call.computation_over(node),
                mode: AggregateMode::Stable,
            }],
            grouping: match GroupKeys::try_new(keys) {
                Ok(keys) => AggregateGrouping::Keys(keys),
                Err(_) => AggregateGrouping::Global {
                    empty: EmptyGroupPolicy::Omit,
                },
            },
            inner_body: vec![Literal::Positive(nodes)],
        }));
        body.bind_calculated(variable);
        Ok(())
    }
}
