//! One rule, over constants of any kind.
use super::{Atom, Bindings, Calculation, Grouping, Relation};
use datalog_structural_model::RuleIndex;
use rdf_reasoning::{OwlCardinalityRuleId, OwlContradictionRuleId, OwlListRuleId, RuleId};
use serde::{Deserialize, Serialize};

/// Which rule derived a fact.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum RuleReference {
    /// A rule of the shared catalogue.
    Catalogue(RuleId),
    /// An inconsistency rule of the shared catalogue. It derives no fact.
    Contradiction(OwlContradictionRuleId),
    /// A rule of the shared catalogue about a list. Its first premise is the fact that
    /// something has the list. The triples of the list itself are not repeated.
    List(OwlListRuleId),
    /// A rule of the shared catalogue that makes two values equal, as a restriction allows
    /// at most one. That the maximum is 1 is no premise of a proof.
    Cardinality(OwlCardinalityRuleId),
    /// The position of a rule in the program that the caller gave.
    Program(RuleIndex),
    /// No rule, but data that belongs to the program of the caller.
    Data,
}
impl From<RuleId> for RuleReference {
    fn from(id: RuleId) -> Self {
        Self::Catalogue(id)
    }
}

/// A variable that gets a new triple term as its value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Creation<T> {
    pub variable: usize,
    /// The components of the triple term. It is not a fact.
    pub triple: Atom<T>,
}

/// A row that must not exist for a match.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Negation<T> {
    /// Of a triple, or of a relation of the program. The premises bind every variable.
    pub atom: Atom<T>,
    /// Its number in the program, if a fact that comes later can make it wrong. The run
    /// then has to find out.
    pub watched: Option<usize>,
}

/// A rule: what follows, and the premises that must all match.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Rule<T> {
    pub id: RuleReference,
    /// Facts that hold for this rule whatever matches, as premises before the others.
    // bounded: one for a rule about a list.
    pub given: Vec<[T; 3]>,
    pub head: Atom<T>,
    // bounded: the premises of one finite rule, as the shared model limits them.
    pub premises: Vec<Atom<T>>,
    /// What to calculate for each match of the premises, in this order.
    // bounded: as `premises`.
    pub calculations: Vec<Calculation<T>>,
    /// Checked once every variable has its value.
    // bounded: as `premises`.
    pub negations: Vec<Negation<T>>,
    /// Terms to make for each match, before the head.
    // bounded: the positions of one head.
    pub creations: Vec<Creation<T>>,
    /// Whether matches are put in groups, of which each concludes one row.
    pub grouping: Option<Grouping>,
    /// Whether it only knows facts that RDF allows, as a rule of SPARQL does. A literal can be
    /// the subject of a fact that another rule needs, and such a fact is none for this one.
    pub only_rdf: bool,
    /// Whether a match counts that can only conclude one of its own premises.
    pub restates: bool,
    /// How many variables there are.
    pub variables: usize,
}
impl<T> Rule<T> {
    /// Bindings without any value.
    pub fn unbound(&self) -> Bindings<T> {
        std::iter::repeat_with(|| None)
            .take(self.variables)
            .collect()
    }
    /// Whether a premise looks into triple terms.
    pub fn reads_triple_terms(&self) -> bool {
        let mut premises = self.premises.iter();
        premises.any(|premise| premise.relation == Relation::TripleTerm)
    }
    /// Whether a premise reads what a `GROUP` calculated, or where a path leads.
    pub fn reads_groups(&self) -> bool {
        let mut premises = self.premises.iter();
        premises.any(|premise| matches!(premise.relation, Relation::Group(_) | Relation::Path(_)))
    }
    /// Whether the rule asks what is in the input.
    pub fn reads_input(&self) -> bool {
        let negated = self.negations.iter().map(|negation| &negation.atom);
        let mut atoms = self.premises.iter().chain(negated);
        atoms.any(|atom| atom.relation == Relation::Input)
    }
    /// Whether a match can become wrong when there are more facts.
    pub const fn is_revocable(&self) -> bool {
        self.has_negation() || self.grouping.is_some()
    }
    /// The rows of a relation of the program itself, for a rule that concludes some.
    pub fn defines(&self) -> Option<Relation> {
        let relation = self.head.relation;
        let is_own = matches!(
            relation,
            Relation::Own(_) | Relation::Group(_) | Relation::Path(_)
        );
        is_own.then_some(relation)
    }
    /// The order in which to read the premises, from a first one. Each next one has
    /// the lowest rank, given which variables the ones before it bind; of equals,
    /// the first of the rule.
    pub fn order<R: PartialOrd>(
        &self,
        first: usize,
        rank: impl FnMut(usize, &[bool]) -> R,
    ) -> Vec<usize> {
        let mut known = vec![false; self.variables];
        self.premises[first].learn(&mut known);
        let left = (0..self.premises.len()).filter(|i| *i != first).collect();
        let mut order = vec![first];
        order.extend(self.order_of(left, known, rank));
        order
    }
    /// The same for some premises, when some variables are known.
    pub fn order_of<R: PartialOrd>(
        &self,
        mut left: Vec<usize>,
        mut known: Vec<bool>,
        mut rank: impl FnMut(usize, &[bool]) -> R,
    ) -> Vec<usize> {
        let mut order = Vec::with_capacity(left.len());
        while !left.is_empty() {
            let mut best = (0, rank(left[0], &known));
            for (place, premise) in left.iter().enumerate().skip(1) {
                let rank = rank(*premise, &known);
                if rank < best.1 {
                    best = (place, rank);
                }
            }
            let premise = left.remove(best.0);
            self.premises[premise].learn(&mut known);
            order.push(premise);
        }
        order
    }
}
impl<T: Clone + Eq> Rule<T> {
    /// What follows from one row, for a rule with one premise.
    pub fn conclude(&self, row: &[T]) -> Option<[T; 3]> {
        let [premise] = self.premises.as_slice() else {
            unreachable!("only rules with one premise are applied to a row");
        };
        let bindings = premise.bind(row, self.unbound())?;
        Some(self.head.ground(&bindings))
    }
    /// The facts that a match uses, in the order of the premises. That a triple term has
    /// certain components is no fact, and neither is a group or a path.
    pub fn evidence(&self, bindings: &Bindings<T>) -> Vec<[T; 3]> {
        let premises = self.premises.iter();
        let premises = premises.filter(|premise| {
            !matches!(
                premise.relation,
                Relation::TripleTerm | Relation::Group(_) | Relation::Path(_)
            )
        });
        let matched = premises.map(|premise| premise.ground(bindings));
        self.given.iter().cloned().chain(matched).collect()
    }
    /// The same facts, for a rule of the shared catalogue with `N` premises.
    pub fn fixed_evidence<const N: usize>(&self, bindings: &Bindings<T>) -> [[T; 3]; N] {
        let facts = self.evidence(bindings).try_into();
        facts.unwrap_or_else(|_| unreachable!("the catalogue fixes the number of premises"))
    }
}
