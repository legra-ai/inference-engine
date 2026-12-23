//! Which literals are equal in a closure.
use super::{super::naive::Triple, Names, Statements};
use std::collections::{BTreeMap, BTreeSet};

/// One literal for each class of equal ones.
#[derive(Default)]
pub struct Spellings(BTreeMap<u64, u64>);
impl Spellings {
    /// By the facts of a closure, which has all of them.
    pub fn of_closure(names: &mut Names, closure: &BTreeSet<Triple>) -> Self {
        let same_as = names.of(&Statements::expand("owl:sameAs"));
        let is_literal = |term: u64| names.text(term).starts_with('"');
        let mut one = BTreeMap::new();
        for [s, p, o] in closure {
            if *p == same_as && is_literal(*s) && is_literal(*o) {
                let least = one.entry(*o).or_insert(*s);
                *least = (*least).min(*s);
            }
        }
        Self(one)
    }
    /// By an output with every spelling: equal literals are in the same facts. Others can
    /// be so too.
    pub fn of_expanded(names: &Names, facts: &BTreeSet<Triple>) -> Self {
        let mut uses = BTreeMap::<u64, Vec<[u64; 2]>>::new();
        for [s, p, o] in facts {
            if names.text(*o).starts_with('"') {
                uses.entry(*o).or_default().push([*s, *p]);
            }
        }
        let mut first = BTreeMap::new();
        let one = |(literal, uses)| (literal, *first.entry(uses).or_insert(literal));
        Self(uses.into_iter().map(one).collect())
    }
    /// The same facts with one spelling for each class.
    pub fn respell(&self, facts: &BTreeSet<Triple>) -> BTreeSet<Triple> {
        let one = |term: &u64| self.0.get(term).copied().unwrap_or(*term);
        facts.iter().map(|[s, p, o]| [*s, *p, one(o)]).collect()
    }
}
