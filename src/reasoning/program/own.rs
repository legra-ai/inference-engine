//! Relations that only a program knows.
use super::{Relation, relation::CONCLUDED_TRIPLE_RELATION};
use datalog_structural_model::{Literal, Program, RuleHead};
use rdf_reasoning::TRIPLE_RELATION;

/// The start of the name of a relation with a class and all classes below it, which is the
/// rest. The executor finds its rows, and no rule concludes one.
pub(crate) const SUBCLASSES: &str = "urn:inference-engine:subclasses:";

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
    /// See [`SUBCLASSES`].
    Subclasses(String),
}
impl OwnName {
    fn text(&self) -> &str {
        match self {
            Self::Absent(name) | Self::Group(name) | Self::Subclasses(name) => name,
        }
    }
}
impl OwnRelations {
    /// Those that the rules of a program conclude, of which some are `groups`, and those that
    /// they read only.
    pub fn of(program: &Program, groups: &[&str]) -> Self {
        let mut own = Self::default();
        for rule in &program.rules {
            if let RuleHead::Atom(atom) = &rule.head
                && !matches!(
                    atom.predicate.as_str(),
                    TRIPLE_RELATION | CONCLUDED_TRIPLE_RELATION
                )
            {
                let name = atom.predicate.as_str();
                let is_group = groups.contains(&name);
                own.place(match is_group {
                    true => OwnName::Group(name.to_owned()),
                    false => OwnName::Absent(name.to_owned()),
                });
            }
            own.read_by(&rule.body);
        }
        own
    }
    fn read_by(&mut self, body: &[Literal]) {
        for literal in body {
            match literal {
                Literal::Positive(atom) if atom.predicate.as_str().starts_with(SUBCLASSES) => {
                    self.place(OwnName::Subclasses(atom.predicate.as_str().to_owned()));
                }
                Literal::Aggregate(group) => self.read_by(&group.inner_body),
                _ => {}
            }
        }
    }
    /// Whether the relation at this place has the groups of a `GROUP`.
    pub fn is_group(&self, place: usize) -> bool {
        matches!(self.names[place], OwnName::Group(_))
    }
    pub fn have_subclasses(&self) -> bool {
        let mut names = self.names.iter();
        names.any(|name| matches!(name, OwnName::Subclasses(_)))
    }
    /// The relations with subclasses, and the class of each.
    #[cfg(feature = "engine")]
    pub fn subclasses(&self) -> impl Iterator<Item = (usize, &str)> {
        let places = self.names.iter().enumerate();
        places.filter_map(|(place, name)| match name {
            OwnName::Subclasses(name) => Some((place, name.strip_prefix(SUBCLASSES)?)),
            _ => None,
        })
    }
    pub fn named(&self, name: &str) -> Option<Relation> {
        let place = self.names.iter().position(|known| known.text() == name)?;
        Some(match self.names[place] {
            OwnName::Absent(_) => Relation::Own(place),
            OwnName::Group(_) | OwnName::Subclasses(_) => Relation::Group(place),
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
            OwnName::Absent(_) | OwnName::Subclasses(_) => self.place(name.clone()),
            OwnName::Group(_) => self.add(name.clone()),
        });
        // bounded: the relations of the other program.
        places.collect()
    }
}
