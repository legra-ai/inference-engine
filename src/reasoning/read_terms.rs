//! Which terms the rules of a selection read.
use super::{RuleBlock, RuleSelection, lists::SAME_AS};
#[cfg(feature = "engine")]
use datalog_structural_model::Atom;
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

/// The terms that a rule needs, if it can tell literals with one value from one literal.
#[cfg(feature = "engine")]
impl RuleSelection {
    /// For each rule that can meet the value of a literal twice, the IRIs that its premises
    /// name. It matches nothing unless there are facts with all of these.
    ///
    /// Such a rule has a variable that can be a literal in two places: in two premises, or
    /// in one and in the fact that follows, which can then repeat a fact for another
    /// spelling. All other rules treat each literal by itself, so that nobody can tell
    /// whether two of them are one.
    pub(crate) fn value_rules(&self) -> impl Iterator<Item = BTreeSet<ConstantSymbol>> + '_ {
        let rules = self.definitions();
        rules.filter(Self::meets_values).map(|rule| {
            // bounded: the constants of one rule.
            let mut terms = BTreeSet::new();
            for atom in Self::premises(&rule) {
                terms.extend(atom.terms.iter().filter_map(|term| match term {
                    Term::Constant(iri) => Some(iri.clone()),
                    _ => None,
                }));
            }
            terms
        })
    }
    fn premises(rule: &Rule) -> impl Iterator<Item = &Atom> {
        rule.body.iter().filter_map(|literal| match literal {
            Literal::Positive(atom) => Some(atom),
            _ => None,
        })
    }
    fn meets_values(rule: &Rule) -> bool {
        // bounded: two places for each premise of one rule, and one.
        let mut places: Vec<&Term> = Self::premises(rule).flat_map(Self::values).collect();
        if let Some(head) = rule.head.as_atom()
            && let [subject, _, object] = head.terms.as_slice()
            // That a term equals itself says nothing about another one.
            && subject != object
        {
            places.extend(Self::values(head).filter(|term| *term == object));
        }
        let mut others = places.iter().enumerate();
        others.any(|(at, term)| places[at + 1..].contains(term))
    }
    /// The variables of an atom that can be a literal in some fact.
    fn values(atom: &Atom) -> impl Iterator<Item = &Term> {
        /// Predicates that the rules name and that can have a literal as their object.
        const OF_LITERALS: [&str; 5] = [
            SAME_AS,
            "http://www.w3.org/2002/07/owl#differentFrom",
            "http://www.w3.org/2002/07/owl#hasValue",
            "http://www.w3.org/2002/07/owl#targetValue",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#first",
        ];
        /// Predicates of facts that rules derive about a literal.
        const ABOUT_LITERALS: [&str; 3] = [
            SAME_AS,
            "http://www.w3.org/2002/07/owl#differentFrom",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
        ];
        let [subject, object] = match atom.terms.as_slice() {
            [subject, Term::Constant(iri), object] => [
                ABOUT_LITERALS.contains(&iri.as_str()).then_some(subject),
                OF_LITERALS.contains(&iri.as_str()).then_some(object),
            ],
            [_, _, object] => [None, Some(object)],
            _ => [None, None],
        };
        let places = subject.into_iter().chain(object);
        places.filter(|term| matches!(term, Term::Variable(_)))
    }
}

#[cfg(all(test, feature = "engine"))]
mod tests;
