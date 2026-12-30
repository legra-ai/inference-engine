//! Parsed statements on their way into the store.
use super::{
    dictionary::{NewTerm, TextHash},
    term::EncodedTerm,
};
use crate::engine::{datatypes::Mentions, id::TermClass};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::{collections::HashMap, error::Error, hash::RandomState, io, sync::Arc};

/// Why a source of statements has no more of them, in its own words.
pub(crate) type BoxedError = Box<dyn Error + Send + Sync>;

#[derive(Clone, Copy)]
struct LocalTerm {
    end: u32,
    class: TermClass,
    hash: TextHash,
    mentions: Mentions,
    /// The datatypes with the value of a literal, one bit each.
    members: u64,
}
/// One statement: its terms by their position in the batch.
#[derive(Clone, Copy)]
pub(super) struct Row {
    pub triple: [u32; 3],
    pub graph: Option<u32>,
}

/// Statements of one part of the input, with each distinct term once.
pub(crate) struct Batch {
    hasher: RandomState,
    texts: String,
    terms: Vec<LocalTerm>,
    // bounded: the terms of one part of the input.
    index: HashMap<TextHash, u32>,
    pub(super) rows: Vec<Row>,
    /// The sets of datatypes met so far, and their bits.
    // bounded: `Batch::SETS` entries.
    sets: Vec<(RdfMappedDatatypeSet, u64)>,
    /// Why the input ends after these rows.
    pub(super) failure: Option<BoxedError>,
}
impl Batch {
    const SETS: usize = 64;
    pub(super) fn new(hasher: RandomState) -> Self {
        Self {
            hasher,
            texts: String::new(),
            terms: Vec::new(),
            index: HashMap::new(),
            rows: Vec::new(),
            sets: Vec::new(),
            failure: None,
        }
    }
    pub const fn rows(&self) -> usize {
        self.rows.len()
    }
    pub fn fail(&mut self, error: impl Into<BoxedError>) {
        self.failure = Some(error.into());
    }
    pub fn explain(&mut self, change: impl FnOnce(BoxedError) -> BoxedError) {
        self.failure = self.failure.take().map(change);
    }
    pub(super) fn text(&self, index: u32) -> &str {
        let start = index.checked_sub(1);
        let start = start.map_or(0, |before| self.terms[before as usize].end);
        &self.texts[start as usize..self.terms[index as usize].end as usize]
    }
    pub(super) fn len(&self) -> usize {
        self.terms.len()
    }
    /// Bytes that this takes until it is stored.
    pub(super) fn bytes(&self) -> usize {
        self.texts.len()
            + self.terms.len() * (size_of::<LocalTerm>() + 32)
            + self.rows.len() * size_of::<Row>()
    }
    pub(super) fn term(&self, index: usize) -> NewTerm<'_> {
        let LocalTerm { class, hash, .. } = self.terms[index];
        NewTerm {
            hash,
            class,
            text: self.text(index as u32),
        }
    }
    /// What a term mentions.
    pub(super) fn mentioned(&self, index: u32) -> Mentions {
        self.terms[index as usize].mentions
    }
    /// The datatypes with the value of a literal, as bits.
    pub(super) fn members(&self, index: usize) -> u64 {
        self.terms[index].members
    }
    fn bits(&mut self, set: RdfMappedDatatypeSet) -> u64 {
        if set.is_empty() {
            return 0;
        }
        if let Some((_, bits)) = self.sets.iter().find(|(known, _)| *known == set) {
            return *bits;
        }
        let bits = Mentions(set).to_bits();
        if self.sets.len() < Self::SETS {
            self.sets.push((set, bits));
        }
        bits
    }
    /// What the terms of some rows mention.
    pub(super) fn mentions(&self, rows: &[Row]) -> Mentions {
        let mut counted = vec![false; self.terms.len()];
        let mut all = Mentions::default();
        for index in rows.iter().flat_map(|row| row.triple) {
            if !std::mem::replace(&mut counted[index as usize], true) {
                all = all.with(self.mentioned(index));
            }
        }
        all
    }
    /// The position of a term, which is added if it is new.
    pub fn encoded(&mut self, term: &EncodedTerm) -> io::Result<u32> {
        let text = term.text.as_str();
        let mut hash = TextHash::of(&self.hasher, text);
        let next = u32::try_from(self.terms.len()).map_err(io::Error::other)?;
        // Two texts with one hash are as good as impossible; the second one then
        // stays out of the index and is resolved as a term of its own.
        loop {
            match self.index.get(&hash) {
                Some(index) if self.text(*index) == text => return Ok(*index),
                Some(_) => hash = hash.other(),
                None => break,
            }
        }
        // Before anything changes, so that a batch goes on without a term that has no room.
        let end = u32::try_from(self.texts.len() + text.len()).map_err(io::Error::other)?;
        self.index.insert(hash, next);
        let members = self.bits(term.members);
        self.texts.push_str(text);
        self.terms.push(LocalTerm {
            end,
            class: term.class,
            hash: TextHash::of(&self.hasher, text),
            mentions: term.mentions,
            members,
        });
        Ok(next)
    }
    pub fn state(&mut self, triple: [u32; 3], graph: Option<u32>) {
        self.rows.push(Row { triple, graph });
    }
    pub(super) fn seal(mut self) -> Arc<Self> {
        self.index = HashMap::new();
        Arc::new(self)
    }
}
