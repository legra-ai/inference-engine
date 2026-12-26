//! What the types of a node allow it to have.
use super::{joined::Joined, pass::Pass, terms::Terms};
use crate::{
    engine::{id::Id, store::key::Order},
    shacl::ByTypes,
};
use std::{
    collections::{HashMap, HashSet},
    io,
};

/// The classes and shapes of [`ByTypes`], with the identifiers of their terms.
#[derive(Debug, Default)]
pub(super) struct TypeProperties {
    // bounded: by the statements of the shapes graph, as are the other ones.
    places: HashMap<u64, usize>,
    properties: Vec<Vec<u64>>,
    more: Vec<Vec<usize>>,
}
impl TypeProperties {
    pub fn new(terms: &Terms<'_>, types: &ByTypes) -> Self {
        let mut found = Self::default();
        for (place, allowing) in types.0.iter().enumerate() {
            if let Some(id) = terms.term(&allowing.id) {
                found.places.insert(id.number(), place);
            }
            let properties = allowing.properties.iter();
            let properties = properties.filter_map(|property| terms.iri(property));
            found.properties.push(properties.map(Id::number).collect());
            found.more.push(allowing.more.clone());
        }
        found
    }
    /// The properties of the instances of some classes, which are given by their places.
    fn allowed(&self, types: &[usize]) -> HashSet<u64> {
        // bounded: by the statements of the shapes graph, as is the other one.
        let mut allowed = HashSet::new();
        let mut seen: HashSet<_> = types.iter().copied().collect();
        let mut open = types.to_vec();
        while let Some(place) = open.pop() {
            allowed.extend(&self.properties[place]);
            let more = self.more[place].iter().copied();
            open.extend(more.filter(|place| seen.insert(*place)));
        }
        allowed
    }
}
/// Looks up the types of one node after the other, in their order.
pub(super) struct TypeReader<'p> {
    known: &'p TypeProperties,
    joined: Joined,
    /// The types of the latest node that the shapes graph has something about.
    // bounded: by the statements of the shapes graph, as is the other one.
    types: Vec<usize>,
    allowed: HashSet<u64>,
    // bounded: one block of rows.
    read: Vec<u64>,
}
impl<'p> TypeReader<'p> {
    pub async fn open(pass: &'p Pass) -> io::Result<Self> {
        let rdf_type = pass.rdf_type.number();
        Ok(Self {
            known: &pass.plan.types,
            joined: Joined::open(&pass.env, &pass.runs, Order::Pso, rdf_type).await?,
            types: Vec::new(),
            allowed: HashSet::new(),
            read: Vec::new(),
        })
    }
    /// `again` if it is the same node as before.
    pub async fn turn_to(&mut self, node: u64, again: bool) -> io::Result<()> {
        if again {
            self.joined.restart();
        }
        // bounded: by the statements of the shapes graph.
        let mut types = Vec::new();
        self.joined.find(node);
        while self.joined.next(&mut self.read).await? {
            let known = self.read.iter();
            types.extend(known.filter_map(|class| self.known.places.get(class)));
        }
        types.sort_unstable();
        types.dedup();
        // Most nodes have the types of the one before.
        if types != self.types {
            self.allowed = self.known.allowed(&types);
            self.types = types;
        }
        Ok(())
    }
    /// Whether the types of the latest node allow a property.
    pub fn allows(&self, property: u64) -> bool {
        self.allowed.contains(&property)
    }
}
