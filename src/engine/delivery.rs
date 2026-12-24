//! How the facts of a run leave the store.
use super::id::{Id, TermClass};
use std::{io, pin::Pin};

/// One term in the dictionary's N-Triples syntax.
#[derive(Clone, Copy)]
pub(crate) struct Term<'a> {
    pub class: TermClass,
    pub text: &'a str,
}
impl TermClass {
    // Only an IRI or a blank can be the subject of an RDF triple, or name a graph.
    pub const fn is_resource(self) -> bool {
        matches!(
            self,
            Self::Iri | Self::ContainerIri | Self::Blank | Self::Witness
        )
    }
    const fn is_iri(self) -> bool {
        matches!(self, Self::Iri | Self::ContainerIri)
    }
}
/// One tuple only; strings are bounded by the limit of a term.
#[derive(Clone, Copy)]
pub(crate) struct Record<'a> {
    pub subject: Term<'a>,
    pub predicate: Term<'a>,
    pub object: Term<'a>,
    pub graph: Option<Term<'a>>,
}
impl Record<'_> {
    /// Whether RDF has a place for each term where it is. Rules also derive others.
    pub fn is_rdf([subject, predicate, _]: &[Id; 3]) -> bool {
        subject.class().is_resource() && predicate.class().is_iri()
    }
}
/// What became of some facts.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Written {
    pub facts: u64,
    /// Generalized tuples that RDF cannot express.
    pub omitted: u64,
}
impl Written {
    pub const fn add(&mut self, other: Self) {
        self.facts += other.facts;
        self.omitted += other.omitted;
    }
}

/// Takes the facts of a run. Several tasks deliver at the same time, in any order.
pub(crate) trait Delivery: Send + Sync {
    /// For the facts of one task.
    fn part(&self) -> Box<dyn DeliveryPart>;
}
/// Collects facts, and passes many of them on together.
pub(crate) trait DeliveryPart: Send {
    fn add(&mut self, record: Record<'_>) -> io::Result<()>;
    /// Whether there are enough to pass them on.
    fn is_full(&self) -> bool;
    /// Wait until there is room for them, and pass them on.
    fn pass_on(&mut self) -> Pin<Box<dyn Future<Output = io::Result<()>> + Send + '_>>;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Takes everything and keeps nothing.
    pub(crate) struct Nowhere;
    impl Delivery for Nowhere {
        fn part(&self) -> Box<dyn DeliveryPart> {
            Box::new(Self)
        }
    }
    impl DeliveryPart for Nowhere {
        fn add(&mut self, _: Record<'_>) -> io::Result<()> {
            Ok(())
        }
        fn is_full(&self) -> bool {
            false
        }
        fn pass_on(&mut self) -> Pin<Box<dyn Future<Output = io::Result<()>> + Send + '_>> {
            Box::pin(std::future::ready(Ok(())))
        }
    }
}
