//! Relations that only a program knows.
use super::{Relation, relation::CONCLUDED_TRIPLE_RELATION};
use datalog_structural_model::{Literal, Program, RuleHead};
use rdf_reasoning::TRIPLE_RELATION;
use std::{collections::HashMap, sync::Arc};

/// The start of the name of a relation with a class and all classes below it, which is the
/// rest. The executor finds its rows, and no rule concludes one.
pub(crate) const SUBCLASSES: &str = "urn:inference-engine:subclasses:";

/// The start of the name of a relation with the nodes that conform to a condition of SHACL rules,
/// whose number is the rest. The executor finds them before each step.
pub(crate) const CONFORMING: &str = "urn:inference-engine:conforming:";

/// The start of the name of a relation with the triples that the query of a SHACL rule makes. The
/// rest is the number of the query, a colon, and the place of the triple in its template. The
/// executor finds these before each step, too.
pub(crate) const CONSTRUCTED: &str = "urn:inference-engine:constructed:";

/// The start of the name of a relation with the pairs of nodes that a property path connects.
pub(crate) const PATHS: &str = "urn:inference-engine:sparql-rl:path:";

/// The start of the name of a relation with the values that several rules put into one group.
pub(crate) const GATHERED: &str = "urn:inference-engine:sparql-rl:nodes:";

/// The relations that a translation made for itself, each at the place that its rows name.
///
/// They have the solutions of a part of a rule, such as the inside of a `NOT`, with any
/// number of positions. The rows are no facts of the graph, and no proof has them.
#[derive(Clone, Debug, Default)]
pub(in crate::reasoning) struct OwnRelations {
    // The steps and layers of one rule set share them.
    // bounded: at most one per rule of a finite program.
    names: Arc<Vec<OwnName>>,
}
/// Stands for the relations of one rule set. All steps and layers of it have the same one.
#[cfg(feature = "engine")]
#[derive(Debug)]
pub(crate) struct RelationsOrigin(Arc<Vec<OwnName>>);
#[cfg(feature = "engine")]
impl PartialEq for RelationsOrigin {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum OwnName {
    Absent(String),
    /// The groups of a `GROUP`. The name is one within a single translation only.
    Group(String),
    /// See [`SUBCLASSES`].
    Subclasses(String),
    /// See [`CONFORMING`].
    Conforming(String),
    /// See [`CONSTRUCTED`].
    Constructed(String),
    /// See [`PATHS`].
    Path(String),
}
impl OwnName {
    fn text(&self) -> &str {
        match self {
            Self::Absent(name)
            | Self::Group(name)
            | Self::Subclasses(name)
            | Self::Conforming(name)
            | Self::Constructed(name)
            | Self::Path(name) => name,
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
                let kind = match groups.contains(&name) {
                    true => OwnName::Group,
                    false if name.starts_with(PATHS) => OwnName::Path,
                    false => OwnName::Absent,
                };
                own.place(kind(name.to_owned()));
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
                Literal::Positive(atom) if atom.predicate.as_str().starts_with(CONFORMING) => {
                    self.place(OwnName::Conforming(atom.predicate.as_str().to_owned()));
                }
                Literal::Positive(atom) if atom.predicate.as_str().starts_with(CONSTRUCTED) => {
                    self.place(OwnName::Constructed(atom.predicate.as_str().to_owned()));
                }
                Literal::Aggregate(group) => self.read_by(&group.inner_body),
                _ => {}
            }
        }
    }
    /// Whether new facts can take rows out of the relation at this place, as they do with the
    /// groups of a `GROUP`.
    pub fn is_replaced(&self, place: usize) -> bool {
        matches!(
            self.names[place],
            OwnName::Group(_) | OwnName::Conforming(_) | OwnName::Constructed(_)
        )
    }
    /// Whether the executor evaluates something for them before each step.
    pub fn have_evaluated(&self) -> bool {
        let mut names = self.names.iter();
        names.any(|name| matches!(name, OwnName::Conforming(_))) || self.have_constructed()
    }
    pub fn have_constructed(&self) -> bool {
        let mut names = self.names.iter();
        names.any(|name| matches!(name, OwnName::Constructed(_)))
    }
    /// The number of the condition, if the relation at this place has conforming nodes.
    #[cfg(feature = "engine")]
    pub fn condition(&self, place: usize) -> Option<usize> {
        match &self.names[place] {
            OwnName::Conforming(name) => name.strip_prefix(CONFORMING)?.parse().ok(),
            _ => None,
        }
    }
    /// The number of the query and the place in its template, if the relation at this place has
    /// the triples of a query.
    #[cfg(feature = "engine")]
    pub fn template(&self, place: usize) -> Option<[usize; 2]> {
        match &self.names[place] {
            OwnName::Constructed(name) => {
                let (query, triple) = name.strip_prefix(CONSTRUCTED)?.split_once(':')?;
                Some([query.parse().ok()?, triple.parse().ok()?])
            }
            _ => None,
        }
    }
    /// What stands for these relations.
    #[cfg(feature = "engine")]
    pub fn origin(&self) -> RelationsOrigin {
        RelationsOrigin(self.names.clone())
    }
    pub fn have_paths(&self) -> bool {
        let mut names = self.names.iter();
        names.any(|name| matches!(name, OwnName::Path(_)))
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
            OwnName::Path(_) => Relation::Path(place),
            OwnName::Group(_)
            | OwnName::Subclasses(_)
            | OwnName::Conforming(_)
            | OwnName::Constructed(_) => Relation::Group(place),
        })
    }
    fn place(&mut self, name: OwnName) -> usize {
        let known = self.names.iter().position(|known| *known == name);
        known.unwrap_or_else(|| self.add(name))
    }
    fn add(&mut self, name: OwnName) -> usize {
        Arc::make_mut(&mut self.names).push(name);
        self.names.len() - 1
    }
}

/// The relations of several programs, which are found without a search.
pub(super) struct SharedRelations {
    all: OwnRelations,
    // bounded: as `all`.
    places: HashMap<OwnName, usize>,
}
impl SharedRelations {
    /// Those of a program, which keep their places.
    pub fn of(all: OwnRelations) -> Self {
        let mut places = HashMap::new();
        for (place, name) in all.names.iter().enumerate() {
            places.entry(name.clone()).or_insert(place);
        }
        Self { all, places }
    }
    /// Take in the relations of another program. The result has the new place of each.
    pub fn include(&mut self, other: &OwnRelations) -> Vec<usize> {
        let places = other.names.iter().map(|name| match name {
            OwnName::Absent(_)
            | OwnName::Subclasses(_)
            | OwnName::Conforming(_)
            | OwnName::Constructed(_)
            | OwnName::Path(_) => {
                let place = self.places.entry(name.clone());
                *place.or_insert_with(|| self.all.add(name.clone()))
            }
            OwnName::Group(_) => self.all.add(name.clone()),
        });
        // bounded: the relations of the other program.
        places.collect()
    }
    pub fn into_relations(self) -> OwnRelations {
        self.all
    }
}
