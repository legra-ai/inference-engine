//! Scratch term identity, with the facts about a term that every pass asks for.
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfSelectedDatatype};

/// Bits of an identifier that hold its class.
pub(crate) const CLASS_BITS: u32 = 7;
const CLASS_MASK: u64 = (1 << CLASS_BITS) - 1;
/// Bytes of a stored identifier.
const ID_BYTES: usize = 5;
/// First class code of a literal whose datatype can be in a datatype map.
const DATATYPES: u64 = 7;

/// What a term is, as far as it can be told without reading its text again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TermClass {
    Iri,
    /// An IRI in the namespace of `rdf:_1`, `rdf:_2` and so on.
    ContainerIri,
    Blank,
    /// A blank node that a closure adds for a member that must exist.
    Witness,
    Triple,
    /// No term: what the storage calls the parts of a triple term. No rule can get it as
    /// a value, and no output has it.
    Structure,
    /// A literal, with its datatype if any datatype map can contain it.
    Literal(Option<RdfMappedDatatype>),
    /// A literal of such a datatype that is ill-typed, or too long to check.
    UncertainLiteral(RdfMappedDatatype),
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
            Self::Structure => 6,
            Self::Literal(Some(datatype)) => DATATYPES + Self::position(datatype),
            Self::UncertainLiteral(datatype) => {
                DATATYPES + CATALOGUE as u64 + Self::position(datatype)
            }
        }
    }
    fn position(datatype: RdfMappedDatatype) -> u64 {
        let position = match datatype {
            RdfMappedDatatype::Default(datatype) => Rdf12Datatype::ALL
                .iter()
                .position(|candidate| *candidate == datatype)
                .expect("every mandatory datatype is catalogued"),
            RdfMappedDatatype::Selected(datatype) => Rdf12Datatype::ALL.len() + datatype.index(),
        };
        position as u64
    }
    fn catalogued(position: usize) -> RdfMappedDatatype {
        match Rdf12Datatype::ALL.get(position) {
            Some(datatype) => RdfMappedDatatype::Default(*datatype),
            None => {
                let position = position - Rdf12Datatype::ALL.len();
                RdfMappedDatatype::Selected(RdfSelectedDatatype::ALL[position])
            }
        }
    }
    pub const fn is_literal(self) -> bool {
        matches!(self, Self::Literal(_) | Self::UncertainLiteral(_))
    }
    /// The datatype of a literal, if any datatype map can contain it.
    pub const fn datatype(self) -> Option<RdfMappedDatatype> {
        match self {
            Self::Literal(datatype) => datatype,
            Self::UncertainLiteral(datatype) => Some(datatype),
            _ => None,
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
            6 => Self::Structure,
            _ => {
                let position = (code - DATATYPES) as usize;
                match position.checked_sub(CATALOGUE) {
                    None => Self::Literal(Some(Self::catalogued(position))),
                    Some(position) => Self::UncertainLiteral(Self::catalogued(position)),
                }
            }
        }
    }
}
/// Datatypes that any map can contain.
const CATALOGUE: usize = Rdf12Datatype::ALL.len() + RdfSelectedDatatype::ALL.len();
const _: () = assert!(DATATYPES as usize + 2 * CATALOGUE <= 1 << CLASS_BITS);

/// One term of the scratch dictionary: its position there and its class.
///
/// The class is part of the identifier, so asking whether a term is a blank, a
/// literal or a triple term costs no storage access. Equal terms have equal
/// identifiers, because the class follows from the term.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct Id(u64);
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
    /// Whether RDF allows a fact with these terms. An object can be any term.
    pub fn are_rdf([subject, predicate, _]: &[Self; 3]) -> bool {
        let subject = subject.class();
        !subject.is_literal()
            && subject != TermClass::Triple
            && matches!(predicate.class(), TermClass::Iri | TermClass::ContainerIri)
    }
    /// Position in the dictionary, from one.
    pub const fn ordinal(self) -> u64 {
        self.0 >> CLASS_BITS
    }
    /// The identifier as a number, in its key order.
    pub const fn number(self) -> u64 {
        self.0
    }
    /// The identifier with a number made by [`Self::number`].
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
}

/// The graph that holds a triple: the default graph or a named one.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct GraphId(Option<Id>);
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
            TermClass::Structure,
            TermClass::Literal(None),
        ]
        .into_iter()
        .chain(datatypes.flat_map(|datatype| {
            let certain = TermClass::Literal(Some(datatype));
            [certain, TermClass::UncertainLiteral(datatype)]
        }));
        let last = Id::MAX.ordinal();
        for class in classes {
            for ordinal in [1, 2, 300, last] {
                let id = Id::new(ordinal, class).unwrap();
                let id = Id::from_number(id.number());
                assert_eq!((id.ordinal(), id.class()), (ordinal, class));
            }
            assert_eq!(Id::new(last + 1, class), None);
        }
    }
    #[test]
    fn the_default_graph_differs_from_every_named_one() {
        let named = GraphId::named(Id::new(1, TermClass::Iri).unwrap());
        assert!(GraphId::DEFAULT < named);
    }
}
