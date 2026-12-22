//! Where the metadata of the run holds personal data.
use super::{detector::PersonalData, kind::PersonalKind};
use oxrdf::{NamedNode, NamedNodeRef, Term};
use std::collections::HashSet;

/// One statement whose subject or object holds personal data.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(in crate::cli) struct Sighting {
    pub(in crate::cli::metadata) focus: NamedNode,
    pub(in crate::cli::metadata) path: NamedNode,
    pub(in crate::cli::metadata) kind: PersonalKind,
}

/// The sightings of one run, each once.
pub(in crate::cli::metadata) struct Sightings<'d> {
    detector: &'d PersonalData,
    // bounded: at most MAXIMUM sightings.
    found: Vec<Sighting>,
    // bounded: as `found`.
    seen: HashSet<Sighting>,
}
impl<'d> Sightings<'d> {
    /// Results beyond these are not reported; the first ones show the problem.
    const MAXIMUM: usize = 1024;

    pub fn new(detector: &'d PersonalData) -> Self {
        Self {
            detector,
            found: Vec::new(),
            seen: HashSet::new(),
        }
    }
    /// Look at one statement that the run writes about itself.
    pub fn observe(&mut self, subject: &NamedNode, predicate: NamedNodeRef<'_>, object: &Term) {
        let object = match object {
            Term::NamedNode(node) => Some(node.as_str()),
            Term::Literal(literal) => Some(literal.value()),
            _ => None,
        };
        let kind = [Some(subject.as_str()), object]
            .into_iter()
            .flatten()
            .find_map(|text| self.detector.find(text));
        let Some(kind) = kind else {
            return;
        };
        let sighting = Sighting {
            focus: subject.clone(),
            path: predicate.into_owned(),
            kind,
        };
        if self.found.len() < Self::MAXIMUM && self.seen.insert(sighting.clone()) {
            self.found.push(sighting);
        }
    }
    pub fn into_found(self) -> Vec<Sighting> {
        self.found
    }
}
