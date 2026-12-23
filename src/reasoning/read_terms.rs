//! Which terms the rules of a selection read.
use super::{RuleBlock, RuleSelection, lists::SAME_AS};
use datalog_structural_model::{ConstantSymbol, Literal, Rule, Term};
use rdf_reasoning::{OwlContradictionRuleId, OwlListRuleId};
use std::{collections::BTreeSet, num::NonZeroUsize};

impl RuleBlock {
    /// The IRIs that the rules of this block itself read, without those of the blocks it
    /// needs. See [`RuleSelection::read_terms`].
    pub fn read_terms(self) -> impl Iterator<Item = ConstantSymbol> {
        RuleSelection::only(self).read_terms()
    }
}
impl RuleSelection {
    /// The IRIs that the rules of the selection name in a premise, and `owl:sameAs` for rules
    /// about lists, as it tells whether a list with several values for one cell is well formed.
    /// Each comes once, in order.
    ///
    /// A statement with another term as its predicate or class matches only rules that
    /// hold for every property or class. A term that a rule only concludes is not here.
    /// All others come from the definitions of the shared catalogue. The literals that the
    /// rules about cardinalities compare with are no IRIs and are not here either.
    pub fn read_terms(&self) -> impl Iterator<Item = ConstantSymbol> + use<> {
        // bounded: the constants of the finite catalogue.
        let mut terms = BTreeSet::new();
        for rule in self.definitions() {
            for literal in &rule.body {
                let Literal::Positive(atom) = literal else {
                    unreachable!("the rules of every block are positive");
                };
                terms.extend(atom.terms.iter().filter_map(|term| match term {
                    Term::Constant(iri) => Some(iri.clone()),
                    _ => None,
                }));
            }
        }
        let reads_lists = self.list_rules().next().is_some() || self.pair_checks().next().is_some();
        terms.extend(reads_lists.then(|| ConstantSymbol::new(SAME_AS)));
        terms.into_iter()
    }
    /// The definition of each rule. A rule about lists is here for one short list, as its
    /// constants are the same for every length.
    fn definitions(&self) -> impl Iterator<Item = Rule> + '_ {
        let facts = self.rules().map(|rule| rule.definition());
        let singles = self.cardinality_rules().map(|rule| rule.definition());
        // Equality keeps terms apart that are stated to be different, whether or not the
        // selection also reports them.
        let apart = self.contains(RuleBlock::OwlEquality);
        let apart = apart.then_some(OwlContradictionRuleId::EqDiff1);
        let checks = self.checks().chain(apart).map(|rule| rule.definition());
        let pairs = self.pair_checks().map(|rule| rule.clause());
        let lists = self.list_rules().chain(pairs).filter_map(Self::of_pair);
        facts.chain(singles).chain(checks).chain(lists)
    }
    /// A rule of a list clause for lists of two members, the least that every clause has
    /// a rule for.
    fn of_pair(clause: OwlListRuleId) -> Option<Rule> {
        const PAIR: NonZeroUsize = NonZeroUsize::new(2).unwrap();
        let mut rules = clause.rules(PAIR).expect("every clause has short lists");
        rules.next()
    }
}
