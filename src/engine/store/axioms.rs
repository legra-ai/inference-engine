//! The triples that hold in every graph.
use crate::engine::id::{Id, TermClass};
use std::{collections::HashSet, io};

/// Triples of the closure of the empty graph, kept out of the output.
///
/// They say nothing about the terms of the input. Reasoning uses them all the same.
#[derive(Clone)]
pub(super) struct Axioms {
    hidden: bool,
    // bounded: MAXIMUM triples; the closure of the empty graph is finite.
    known: HashSet<[Id; 3]>,
    /// The container property that stands for all of them in `known`.
    container: Option<Id>,
}
impl Axioms {
    /// More than the closure of the empty graph has with every datatype.
    const MAXIMUM: usize = 4096;

    pub fn new(hidden: bool) -> Self {
        Self {
            hidden,
            known: HashSet::new(),
            container: None,
        }
    }
    pub fn learn(&mut self, triple: [Id; 3]) -> io::Result<()> {
        if self.known.len() == Self::MAXIMUM {
            return Err(io::Error::other("too many axiomatic triples"));
        }
        let mut containers = triple.iter().filter(|id| Self::is_container(id));
        self.container = self.container.or(containers.next().copied());
        self.known.insert(triple);
        Ok(())
    }
    /// Whether the output has none of them.
    pub const fn are_hidden(&self) -> bool {
        self.hidden
    }
    /// Whether an inferred triple is left out of the output.
    pub fn hides(&self, triple: &[Id; 3]) -> bool {
        self.hidden
            && (triple.iter().any(|id| id.class() == TermClass::Witness) || self.has(triple))
    }
    /// Every container property has the axioms of the first one.
    fn has(&self, triple: &[Id; 3]) -> bool {
        let mut containers = triple.iter().filter(|id| Self::is_container(id));
        let (Some(first), Some(known)) = (containers.next(), self.container) else {
            return self.known.contains(triple);
        };
        containers.all(|other| other == first)
            && self
                .known
                .contains(&triple.map(|id| if id == *first { known } else { id }))
    }
    fn is_container(id: &Id) -> bool {
        id.class() == TermClass::ContainerIri
    }
}
