//! Which relations the rules of a program can use.
use super::{Relation, relation::CONCLUDED_TRIPLE_RELATION};

/// The relations that some rules may read, and the one that they conclude.
pub(in crate::reasoning) struct Signature<'a> {
    pub(super) premises: &'a [Relation],
    pub(super) head: Head<'a>,
    /// Whether rules can conclude relations that only the program knows, to negate them.
    pub(super) is_translation: bool,
}
pub(super) enum Head<'a> {
    Triple,
    /// A triple, of which a term can be a new triple term.
    TripleOfNewTerms,
    /// Not a fact but a report, by name.
    Diagnostic(&'a str),
    /// Facts that contradict each other, by name.
    Violation(&'a str),
}
impl<'a> Signature<'a> {
    pub const GRAPH: Signature<'static> = Signature {
        premises: &[Relation::Triple],
        head: Head::Triple,
        is_translation: false,
    };
    /// What another language was translated to. A `NOT` of it can need a relation of its own.
    pub const TRANSLATION: Signature<'static> = Signature {
        premises: &[Relation::Triple, Relation::Input],
        head: Head::Triple,
        is_translation: true,
    };
    pub const LITERALS: Signature<'static> = Signature {
        premises: &[Relation::LiteralDatatype],
        head: Head::Triple,
        is_translation: false,
    };
    pub const OCCURRENCES: Signature<'static> = Signature {
        premises: &[Relation::AppearingTerm, Relation::AppearingTriple],
        head: Head::Triple,
        is_translation: false,
    };
    pub const PROPOSITIONS: Signature<'static> = Signature {
        premises: &[Relation::Triple],
        head: Head::TripleOfNewTerms,
        is_translation: false,
    };
    pub const fn diagnostic(relation: &'a str) -> Self {
        Self {
            premises: &[Relation::Triple],
            head: Head::Diagnostic(relation),
            is_translation: false,
        }
    }
    pub(super) fn premise(&self, name: &str) -> Option<Relation> {
        Relation::named(name).filter(|relation| self.premises.contains(relation))
    }
    pub(super) fn conclusion(&self, name: &str) -> Option<Relation> {
        match self.head {
            Head::Diagnostic(relation) => (relation == name).then_some(Relation::Diagnostic),
            Head::Violation(relation) => (relation == name).then_some(Relation::Violation),
            _ if self.is_translation && name == CONCLUDED_TRIPLE_RELATION => Some(Relation::Triple),
            _ => Relation::named(name).filter(|relation| *relation == Relation::Triple),
        }
    }
}
