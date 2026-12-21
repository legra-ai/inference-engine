//! Scratch term identity, with the facts about a term that every pass asks for.
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfSelectedDatatype};

/// Bits of an identifier that hold its class.
const CLASS_BITS: u32 = 6;
const CLASS_MASK: u64 = (1 << CLASS_BITS) - 1;
/// Bytes of a stored identifier.
pub(super) const ID_BYTES: usize = 5;
/// First class code of a literal whose datatype can be in a datatype map.
const DATATYPES: u64 = 6;

/// What a term is, as far as it can be told without reading its text again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TermClass {
    Iri,
    /// An IRI in the namespace of `rdf:_1`, `rdf:_2` and so on.
    ContainerIri,
    Blank,
    /// A blank node that a closure adds for a member that must exist.
    Witness,
    Triple,
    /// A literal, with its datatype if any datatype map can contain it.
    Literal(Option<RdfMappedDatatype>),
}
impl TermClass {
    fn code(self) -> u64 {
        match self {
            Self::Iri => 0,
            Self::ContainerIri => 1,
            Self::Blank => 2,
            Self::Triple => 3,
            Self::Literal(None) => 4,
            Self::Witness => 5,
            Self::Literal(Some(RdfMappedDatatype::Default(datatype))) => {
                DATATYPES
                    + Rdf12Datatype::ALL
                        .iter()
                        .position(|candidate| *candidate == datatype)
                        .expect("every mandatory datatype is catalogued")
                        as u64
            }
            Self::Literal(Some(RdfMappedDatatype::Selected(datatype))) => {
                DATATYPES + (Rdf12Datatype::ALL.len() + datatype.index()) as u64
            }
        }
    }
    fn from_code(code: u64) -> Self {
        match code {
            0 => Self::Iri,
            1 => Self::ContainerIri,
            2 => Self::Blank,
            3 => Self::Triple,
            4 => Self::Literal(None),
            5 => Self::Witness,
            _ => {
                let index = (code - DATATYPES) as usize;
                Self::Literal(Some(match Rdf12Datatype::ALL.get(index) {
                    Some(datatype) => RdfMappedDatatype::Default(*datatype),
                    None => RdfMappedDatatype::Selected(
                        RdfSelectedDatatype::ALL[index - Rdf12Datatype::ALL.len()],
                    ),
                }))
            }
        }
    }
}
const _: () = assert!(
    DATATYPES as usize + Rdf12Datatype::ALL.len() + RdfSelectedDatatype::ALL.len()
        <= 1 << CLASS_BITS
);

/// One term of the scratch dictionary: its position there and its class.
///
/// The class is part of the identifier, so asking whether a term is a blank, a
/// literal or a triple term costs no storage access. Equal terms have equal
/// identifiers, because the class follows from the term.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct Id(u64);
impl Id {
    pub const MIN: Self = Self(0);
    pub const MAX: Self = Self((1 << (ID_BYTES * 8)) - 1);

    /// The identifier of the `ordinal`th dictionary entry, or `None` when the
    /// stored width cannot hold it.
    pub fn new(ordinal: u64, class: TermClass) -> Option<Self> {
        (ordinal <= Self::MAX.0 >> CLASS_BITS).then(|| Self(ordinal << CLASS_BITS | class.code()))
    }
    pub fn class(self) -> TermClass {
        TermClass::from_code(self.0 & CLASS_MASK)
    }
    /// Position in the dictionary, from one.
    pub const fn ordinal(self) -> u64 {
        self.0 >> CLASS_BITS
    }
    pub fn to_bytes(self) -> [u8; ID_BYTES] {
        let [_, _, _, bytes @ ..] = self.0.to_be_bytes();
        bytes
    }
    pub fn from_bytes(bytes: [u8; ID_BYTES]) -> Self {
        let [a, b, c, d, e] = bytes;
        Self(u64::from_be_bytes([0, 0, 0, a, b, c, d, e]))
    }
}

/// The graph that holds a triple: the default graph or a named one.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct GraphId(Option<Id>);
impl GraphId {
    pub const DEFAULT: Self = Self(None);
    /// The empty graph, closed to learn what holds in every graph. No input has it:
    /// its name is the last identifier of the dictionary, which is never reached.
    pub const EMPTY: Self = Self(Some(Id(Id::MAX.0 & !CLASS_MASK)));
    pub const fn named(name: Id) -> Self {
        Self(Some(name))
    }
    pub const fn name(self) -> Option<Id> {
        self.0
    }
    // No dictionary entry has ordinal zero, so its identifier is free.
    pub fn to_bytes(self) -> [u8; ID_BYTES] {
        self.0.unwrap_or(Id::MIN).to_bytes()
    }
    pub fn from_bytes(bytes: [u8; ID_BYTES]) -> Self {
        let id = Id::from_bytes(bytes);
        Self((id != Id::MIN).then_some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classes_and_ordinals_survive_the_stored_form() {
        let datatypes = Rdf12Datatype::ALL
            .iter()
            .map(|datatype| RdfMappedDatatype::Default(*datatype))
            .chain(RdfSelectedDatatype::ALL.map(RdfMappedDatatype::Selected));
        let classes = [
            TermClass::Iri,
            TermClass::ContainerIri,
            TermClass::Blank,
            TermClass::Witness,
            TermClass::Triple,
            TermClass::Literal(None),
        ]
        .into_iter()
        .chain(datatypes.map(|datatype| TermClass::Literal(Some(datatype))));
        let last = Id::MAX.ordinal();
        for class in classes {
            for ordinal in [1, 2, 300, last] {
                let id = Id::new(ordinal, class).unwrap();
                let id = Id::from_bytes(id.to_bytes());
                assert_eq!((id.ordinal(), id.class()), (ordinal, class));
            }
            assert_eq!(Id::new(last + 1, class), None);
        }
    }
    #[test]
    fn the_default_graph_differs_from_every_named_one() {
        let named = GraphId::named(Id::new(1, TermClass::Iri).unwrap());
        for graph in [GraphId::DEFAULT, named] {
            assert_eq!(GraphId::from_bytes(graph.to_bytes()), graph);
        }
        assert!(GraphId::DEFAULT < named);
    }
}
