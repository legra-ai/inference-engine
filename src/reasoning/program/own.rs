//! Relations that only a program knows.
use super::Relation;
use datalog_structural_model::{Program, RuleHead};
use rdf_reasoning::TRIPLE_RELATION;

/// The relations that a translation made for itself, each at the place that its rows name.
///
/// They have the solutions of a part of a rule, such as the inside of a `NOT`, with any
/// number of positions. The rows are no facts of the graph, and no proof has them.
#[derive(Clone, Debug, Default)]
pub(in crate::reasoning) struct OwnRelations {
    // bounded: at most one per rule of a finite program.
    names: Vec<String>,
}
impl OwnRelations {
    /// Those that the rules of a program conclude.
    pub fn of(program: &Program) -> Self {
        let mut own = Self::default();
        for rule in &program.rules {
            if let RuleHead::Atom(atom) = &rule.head
                && atom.predicate.as_str() != TRIPLE_RELATION
            {
                own.place(atom.predicate.as_str());
            }
        }
        own
    }
    pub fn named(&self, name: &str) -> Option<Relation> {
        let place = self.names.iter().position(|known| known == name);
        place.map(Relation::Own)
    }
    fn place(&mut self, name: &str) -> usize {
        let known = self.names.iter().position(|known| known == name);
        known.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        })
    }
    /// Take in the relations of another program. The result has the new place of each.
    pub fn include(&mut self, other: &Self) -> Vec<usize> {
        // bounded: the relations of the other program.
        other.names.iter().map(|name| self.place(name)).collect()
    }
}
