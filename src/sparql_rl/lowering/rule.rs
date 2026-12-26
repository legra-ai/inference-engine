use super::conjunction::Conjunction;
use super::symbols::Atoms;
use super::{LoweringError, LoweringErrorReason};
use crate::sparql_rl::{MatchedGraph, Rule};
use crate::sparql_syntax::Position;
use datalog_structural_model::{
    Atom, BindExpr, HeadConjunction, Literal, PredicateSymbol, Rule as DatalogRule, RuleHead, Term,
    VariableSymbol,
};
use std::collections::HashSet;

pub(super) type Step<T> = Result<T, (Position, LoweringErrorReason)>;

/// Translates one rule.
pub(super) struct RuleLowering {
    /// The number of the rule in the rule set, for the names of its relations.
    index: usize,
    names: usize,
    relations: usize,
    /// The relation of what it concludes.
    concludes: PredicateSymbol,
    /// Rules for the relations that only this rule uses.
    // bounded: at most three per element of the body, and some for each step of a path.
    pub rules: Vec<DatalogRule>,
}
impl RuleLowering {
    /// The Datalog rules for a rule: those that others need first, and its own last. None
    /// if the rule has an empty head.
    pub fn lower(
        index: usize,
        rule: &Rule,
        concludes: PredicateSymbol,
    ) -> Result<Vec<DatalogRule>, LoweringError> {
        let mut lowering = Self {
            index,
            names: 0,
            relations: 0,
            concludes,
            rules: Vec::new(),
        };
        let lowered = lowering.rule(rule);
        lowered.map_err(|(position, reason)| LoweringError {
            position,
            rule: Some(Box::new(rule.label(index))),
            reason,
        })?;
        Ok(lowering.rules)
    }
    fn rule(&mut self, rule: &Rule) -> Step<()> {
        // The body of a rule without a head is still checked for what is not supported.
        let mut body = Conjunction::default();
        self.sequence(&rule.body, rule.graph, &mut body)?;
        let in_head = |reason| (rule.position, reason);
        let templates = Atoms::template(self.concludes.clone());
        let mut made = HashSet::new();
        // bounded: written out in the head of one rule.
        let mut atoms = Vec::with_capacity(rule.head.len());
        for template in &rule.head {
            atoms.push(templates.atom(template).map_err(in_head)?);
            template.visit_blank_nodes(&mut |node| {
                let var = node.made();
                if made.insert(var.clone()) {
                    let expr = BindExpr::FreshBNode;
                    body.literals.push(Literal::Bind { var, expr });
                }
            });
        }
        let head = match <[Atom; 1]>::try_from(atoms) {
            Ok([atom]) => RuleHead::Atom(atom),
            Err(atoms) => match HeadConjunction::try_new(atoms) {
                Ok(atoms) => RuleHead::Conjunction(atoms),
                Err(_) => {
                    self.rules.clear();
                    return Ok(());
                }
            },
        };
        self.rules.push(DatalogRule::new(head, body.literals));
        Ok(())
    }
    /// A variable that the text cannot name.
    pub fn fresh(&mut self) -> VariableSymbol {
        self.names += 1;
        VariableSymbol::new(format!("#{}", self.names))
    }
    /// An atom of a relation that no other rule uses.
    pub fn own_atom(&mut self, purpose: &str, variables: &[VariableSymbol]) -> Atom {
        self.relations += 1;
        let (rule, number) = (self.index, self.relations);
        let name = format!("urn:inference-engine:sparql-rl:{purpose}:{rule}:{number}");
        Atom {
            predicate: PredicateSymbol::new(name),
            terms: variables.iter().cloned().map(Term::Variable).collect(),
        }
    }
    /// An atom with every variable that has a value and a fact for every solution so far.
    /// The body continues from it, so nothing is calculated twice.
    pub fn solutions(&mut self, body: &mut Conjunction) -> Atom {
        if let Some(atom) = &body.solutions {
            return atom.clone();
        }
        let atom = self.own_atom("solutions", body.variables());
        let literals = std::mem::take(&mut body.literals);
        self.rules.push(DatalogRule::new(atom.clone(), literals));
        body.restart(atom.clone());
        atom
    }
    /// The graph that patterns inside a `NOT` or `GROUP` match.
    pub const fn inner_graph(outer: MatchedGraph, inner: MatchedGraph) -> MatchedGraph {
        match outer {
            MatchedGraph::Everything => inner,
            MatchedGraph::Base => MatchedGraph::Base,
        }
    }
}
