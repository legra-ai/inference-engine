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
    names: Vec<OwnName>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
enum OwnName {
    Absent(String),
    /// The groups of a `GROUP`. The name is one within a single translation only.
    Group(String),
}
impl OwnName {
    fn text(&self) -> &str {
        match self {
            Self::Absent(name) | Self::Group(name) => name,
        }
    }
}
impl OwnRelations {
    /// Those that the rules of a program conclude, of which some are `groups`.
    pub fn of(program: &Program, groups: &[&str]) -> Self {
        let mut own = Self::default();
        for rule in &program.rules {
            if let RuleHead::Atom(atom) = &rule.head
                && atom.predicate.as_str() != TRIPLE_RELATION
            {
                let name = atom.predicate.as_str();
                let is_group = groups.contains(&name);
                own.place(match is_group {
                    true => OwnName::Group(name.to_owned()),
                    false => OwnName::Absent(name.to_owned()),
                });
            }
        }
        own
    }
    pub fn named(&self, name: &str) -> Option<Relation> {
        let place = self.names.iter().position(|known| known.text() == name)?;
        Some(match self.names[place] {
            OwnName::Absent(_) => Relation::Own(place),
            OwnName::Group(_) => Relation::Group(place),
        })
    }
    fn place(&mut self, name: OwnName) -> usize {
        let known = self.names.iter().position(|known| *known == name);
        known.unwrap_or_else(|| self.add(name))
    }
    fn add(&mut self, name: OwnName) -> usize {
        self.names.push(name);
        self.names.len() - 1
    }
    /// Take in the relations of another program. The result has the new place of each.
    pub fn include(&mut self, other: &Self) -> Vec<usize> {
        let places = other.names.iter().map(|name| match name {
            OwnName::Absent(_) => self.place(name.clone()),
            OwnName::Group(_) => self.add(name.clone()),
        });
        // bounded: the relations of the other program.
        places.collect()
    }
}
