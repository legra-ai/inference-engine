//! What the datatype checks of the `rdfs` profile found, in terms of scratch storage.
use super::id::{GraphId, ID_BYTES, Id};
use rdf_reasoning::{RdfMappedDatatypeSet, RdfSelectedDatatype};
use redb::{Key, TypeName, Value};
use std::cmp::Ordering;

/// The kinds of finding, in the order in which they are listed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FindingKind {
    IllTypedLiteral,
    LiteralOutsideDatatype,
    DatatypeAsValue,
    FalseDatatypeInclusion,
    EmptyValueIntersection,
    UncheckedLiteral,
}
impl FindingKind {
    pub const ALL: [Self; 6] = [
        Self::IllTypedLiteral,
        Self::LiteralOutsideDatatype,
        Self::DatatypeAsValue,
        Self::FalseDatatypeInclusion,
        Self::EmptyValueIntersection,
        Self::UncheckedLiteral,
    ];
    /// What the summary counts.
    pub const fn counted(self) -> &'static str {
        match self {
            Self::IllTypedLiteral => "literals without a valid lexical form",
            Self::LiteralOutsideDatatype => "literals outside a datatype required of them",
            Self::DatatypeAsValue => "datatypes used as a literal value",
            Self::FalseDatatypeInclusion => "false subclass statements between datatypes",
            Self::EmptyValueIntersection => "resources in datatypes without a common value",
            Self::UncheckedLiteral => "literals too large to check",
        }
    }
}

/// One distinct finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Finding {
    pub graph: GraphId,
    pub kind: FindingKind,
    /// The triple that shows the problem, if one does.
    pub statement: Option<[Id; 3]>,
    /// The literal or resource with the problem.
    pub member: Id,
    /// The datatypes that conflict with it.
    pub datatypes: RdfMappedDatatypeSet,
}

/// Bytes of a stored finding: graph, kind, statement, member and datatypes.
const FINDING_BYTES: usize = 5 * ID_BYTES + 1 + size_of::<u64>();

impl Finding {
    // Every datatype that a map can contain, one bit each.
    fn catalogue() -> impl Iterator<Item = (u64, rdf_reasoning::RdfMappedDatatype)> {
        RdfMappedDatatypeSet::with_defaults(RdfSelectedDatatype::ALL)
            .iter()
            .enumerate()
            .map(|(index, datatype)| (1 << index, datatype))
    }
    fn to_bytes(self) -> [u8; FINDING_BYTES] {
        let datatypes: u64 = Self::catalogue()
            .filter(|(_, datatype)| self.datatypes.contains(*datatype))
            .map(|(bit, _)| bit)
            .sum();
        // No dictionary entry is `Id::MIN`, so it stands for an absent statement.
        let [subject, predicate, object] = self.statement.unwrap_or([Id::MIN; 3]);
        let mut fields = self
            .graph
            .to_bytes()
            .into_iter()
            .chain([self.kind as u8])
            .chain(
                [subject, predicate, object, self.member]
                    .into_iter()
                    .flat_map(Id::to_bytes),
            )
            .chain(datatypes.to_be_bytes());
        std::array::from_fn(|_| fields.next().expect("a finding has a fixed width"))
    }
    fn from_bytes(data: &[u8]) -> Self {
        let (graph, rest) = data.split_first_chunk().expect("a graph");
        let (kind, rest) = rest.split_first().expect("a kind");
        let (ids, rest) = rest.split_at(4 * ID_BYTES);
        let [subject, predicate, object, member] = std::array::from_fn(|index| {
            let start = index * ID_BYTES;
            Id::from_bytes(std::array::from_fn(|byte| ids[start + byte]))
        });
        let datatypes = u64::from_be_bytes(rest.try_into().expect("datatypes"));
        Self {
            graph: GraphId::from_bytes(*graph),
            kind: FindingKind::ALL[usize::from(*kind)],
            statement: (subject != Id::MIN).then_some([subject, predicate, object]),
            member,
            datatypes: Self::catalogue()
                .filter(|(bit, _)| datatypes & bit != 0)
                .map(|(_, datatype)| datatype)
                .collect(),
        }
    }
}
impl Value for Finding {
    type SelfType<'a> = Self;
    type AsBytes<'a> = [u8; FINDING_BYTES];
    fn fixed_width() -> Option<usize> {
        Some(FINDING_BYTES)
    }
    fn from_bytes<'a>(data: &'a [u8]) -> Self
    where
        Self: 'a,
    {
        Self::from_bytes(data)
    }
    fn as_bytes<'a, 'b: 'a>(value: &'a Self) -> [u8; FINDING_BYTES]
    where
        Self: 'b,
    {
        value.to_bytes()
    }
    fn type_name() -> TypeName {
        TypeName::new("inference-engine::finding")
    }
}
impl Key for Finding {
    fn compare(left: &[u8], right: &[u8]) -> Ordering {
        left.cmp(right)
    }
}

/// Distinct findings per kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct FindingCounts([u64; FindingKind::ALL.len()]);
impl FindingCounts {
    pub fn add(&mut self, kind: FindingKind) {
        self.0[kind as usize] += 1;
    }
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
    /// Kinds that occur, with their counts.
    pub fn iter(&self) -> impl Iterator<Item = (FindingKind, u64)> {
        FindingKind::ALL
            .into_iter()
            .zip(self.0)
            .filter(|(_, count)| *count > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::id::TermClass;

    #[test]
    fn findings_survive_the_stored_form() {
        let id = |ordinal| Id::new(ordinal, TermClass::Iri).unwrap();
        let all = RdfMappedDatatypeSet::with_defaults(RdfSelectedDatatype::ALL);
        for (index, kind) in FindingKind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, index);
            for (graph, statement, datatypes) in [
                (GraphId::DEFAULT, None, RdfMappedDatatypeSet::EMPTY),
                (GraphId::named(id(9)), Some([id(1), id(2), id(3)]), all),
            ] {
                let finding = Finding {
                    graph,
                    kind,
                    statement,
                    member: id(4),
                    datatypes,
                };
                assert_eq!(Finding::from_bytes(&finding.to_bytes()), finding);
            }
        }
    }
}
