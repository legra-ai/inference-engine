//! Which term of a class represents it.
use super::{super::Env, values::Identity};
use crate::engine::id::{Id, TermClass};
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype};
use std::collections::HashSet;

/// Terms for which code outside the rules looks, by the identifier that it has for
/// them. They always represent their class, so that it keeps finding them.
#[derive(Debug)]
pub(in crate::engine::store) struct Ranks {
    // bounded: the names of RDF, RDFS and the mapped datatypes.
    fixed: HashSet<u64>,
    identity: Identity,
}
/// Smaller ranks first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Fixed,
    /// A literal of a recognized datatype. Its value is that of the class.
    Literal,
    /// Facts about the parts of a triple term are found through it.
    Triple,
    Other,
}
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDF_NAMES: [&str; 21] = [
    "Alt",
    "Bag",
    "CompoundLiteral",
    "HTML",
    "JSON",
    "List",
    "Property",
    "Seq",
    "Statement",
    "XMLLiteral",
    "direction",
    "first",
    "language",
    "nil",
    "object",
    "predicate",
    "reifies",
    "rest",
    "subject",
    "type",
    "value",
];
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const RDFS_NAMES: [&str; 16] = [
    "Class",
    "Container",
    "ContainerMembershipProperty",
    "Datatype",
    "Literal",
    "Proposition",
    "Resource",
    "comment",
    "domain",
    "isDefinedBy",
    "label",
    "member",
    "range",
    "seeAlso",
    "subClassOf",
    "subPropertyOf",
];
impl Ranks {
    /// The IRIs of the terms with a fixed meaning, of which some datatypes are recognized.
    pub fn names(map: RdfMappedDatatypeSet) -> impl Iterator<Item = String> {
        let name = |space: &'static str| move |name| format!("{space}{name}");
        let datatypes = Rdf12Datatype::ALL.iter().map(|datatype| datatype.iri());
        // `rdf:PlainLiteral` is a name of OWL 2 RL and not of RDF, so other runs do not
        // know it.
        let selected = RdfSelectedDatatype::ALL
            .into_iter()
            .filter(move |datatype| {
                *datatype != RdfSelectedDatatype::PlainLiteral
                    || map.contains(RdfMappedDatatype::Selected(*datatype))
            });
        let selected = selected.map(|datatype| datatype.iri());
        let datatypes = datatypes.chain(selected).map(str::to_owned);
        let names = RDF_NAMES.into_iter().map(name(RDF));
        names
            .chain(RDFS_NAMES.into_iter().map(name(RDFS)))
            .chain(datatypes)
    }
    pub fn new(fixed: impl Iterator<Item = Id>, identity: Identity) -> Self {
        Self {
            identity,
            fixed: fixed.map(Id::number).collect(),
        }
    }
    fn kind(&self, term: u64) -> Kind {
        match Id::from_number(term).class() {
            TermClass::ContainerIri => Kind::Fixed,
            TermClass::Iri if self.fixed.contains(&term) => Kind::Fixed,
            _ if self.is_literal(term) => Kind::Literal,
            TermClass::Triple => Kind::Triple,
            _ => Kind::Other,
        }
    }
    /// Which of two terms represents both. Among terms of one kind it is the smaller
    /// identifier: the one that the input has first.
    pub fn first(&self, a: u64, b: u64) -> [u64; 2] {
        if (self.kind(a), a) <= (self.kind(b), b) {
            [a, b]
        } else {
            [b, a]
        }
    }
    /// Whether a term has a value or a meaning that its representative does not have.
    pub fn is_lost(&self, term: u64, representative: u64) -> bool {
        self.kind(representative) == Kind::Fixed
            && matches!(self.kind(term), Kind::Fixed | Kind::Literal)
    }
    /// Whether the class of this representative has a value.
    pub fn is_literal(&self, term: u64) -> bool {
        self.identity.datatype(Id::from_number(term)).is_some()
    }
    /// Terms that a table in memory can have.
    pub fn table_limit(env: &Env) -> usize {
        /// A slot of a hash table, and what growing takes for a while.
        const SLOT: u64 = 24;
        let slots = (env.budget.working() / 4 / SLOT).max(4096);
        // A table of a power of two slots is filled up to seven eighths.
        ((1_u64 << slots.ilog2()) / 8 * 7) as usize
    }
}
