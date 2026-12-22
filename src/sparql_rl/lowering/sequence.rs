use super::conditions::Truth;
use super::conjunction::Conjunction;
use super::expressions::Lowered;
use super::plain::Plain;
use super::rule::{RuleLowering, Step};
use super::symbols::Atoms;
use crate::sparql_rl::{Element, MatchedGraph, RuleElement};
use crate::sparql_syntax::Expression;
use datalog_structural_model::{BindExpr, BuiltinFilter, Literal, Term, VariableSymbol};

impl RuleLowering {
    /// Add the elements of a sequence to a body.
    pub fn sequence(
        &mut self,
        elements: &[RuleElement],
        graph: MatchedGraph,
        body: &mut Conjunction,
    ) -> Step<()> {
        for part in elements {
            let here = |reason| (part.position, reason);
            match &part.element {
                Element::Triple(pattern) => {
                    let atom = Atoms::pattern(graph).atom(pattern).map_err(here)?;
                    body.matches(atom, || self.fresh());
                }
                Element::Filter(condition) => self.filter(condition, body).map_err(here)?,
                Element::Set(set) => {
                    let expr = set.expression.value().map_err(here)?;
                    let var = VariableSymbol::from(&set.variable);
                    body.bind_calculated(var.clone());
                    body.literals.push(Literal::Bind { var, expr });
                }
                Element::Not(negation) => {
                    let graph = Self::inner_graph(graph, negation.graph);
                    self.negation(&negation.body, graph, body)?;
                }
                Element::Group(group) => self.group(group, graph, body)?,
            }
        }
        Ok(())
    }
    fn filter(&mut self, condition: &Expression, body: &mut Conjunction) -> Lowered<()> {
        let condition = condition.condition()?;
        if let Some(filter) = Plain::filter(&condition) {
            body.literals.push(Literal::Filter(filter));
            return Ok(());
        }
        // Calculate it as a value, so that an error in one part of an OR stays there.
        let var = self.fresh();
        let is_true = BuiltinFilter::Eq(Term::Variable(var.clone()), Truth::constant(true)?);
        let expr = BindExpr::Boolean(Box::new(condition));
        body.literals.push(Literal::Bind { var, expr });
        body.literals.push(Literal::Filter(is_true));
        Ok(())
    }
}
