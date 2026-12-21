//! Parsed statements on their way into the store.
use super::{
    dictionary::{NewTerm, TextHash},
    term::EncodedTerm,
};
use crate::cli::{datatypes::Mentions, id::TermClass};
use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    io,
    sync::Arc,
};

#[derive(Clone, Copy)]
struct LocalTerm {
    end: u32,
    class: TermClass,
    hash: TextHash,
    mentions: Mentions,
}
/// One statement: its terms by their position in the batch.
#[derive(Clone, Copy)]
pub(super) struct Row {
    pub triple: [u32; 3],
    pub graph: Option<u32>,
}

/// Statements of one part of the input, with each distinct term once.
pub(in crate::cli) struct Batch {
    hasher: RandomState,
    texts: String,
    terms: Vec<LocalTerm>,
    // bounded: the terms of one part of the input.
    index: HashMap<TextHash, u32>,
    pub(super) rows: Vec<Row>,
    /// Why the input ends after these rows.
    pub(super) failure: Option<anyhow::Error>,
}
impl Batch {
    pub(super) fn new(hasher: RandomState) -> Self {
        Self {
            hasher,
            texts: String::new(),
            terms: Vec::new(),
            index: HashMap::new(),
            rows: Vec::new(),
            failure: None,
        }
    }
    pub const fn rows(&self) -> usize {
        self.rows.len()
    }
    pub fn fail(&mut self, error: anyhow::Error) {
        self.failure = Some(error);
    }
    pub fn explain(&mut self, change: impl FnOnce(anyhow::Error) -> anyhow::Error) {
        self.failure = self.failure.take().map(change);
    }
    fn text(&self, index: u32) -> &str {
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
    /// What the terms of some rows mention.
    pub(super) fn mentions(&self, rows: &[Row]) -> Mentions {
        let mut counted = vec![false; self.terms.len()];
        let mut all = Mentions::default();
        for index in rows.iter().flat_map(|row| row.triple) {
            if !std::mem::replace(&mut counted[index as usize], true) {
                let mentions = self.terms[index as usize].mentions;
                if mentions != Mentions::default() && !mentions.0.is_subset_of(all.0) {
                    all = all.with(mentions);
                }
            }
        }
        all
    }
    /// The position of a term, which is added if it is new.
    pub fn add(&mut self, text: &str, class: TermClass, mentions: Mentions) -> io::Result<u32> {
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
        self.index.insert(hash, next);
        self.texts.push_str(text);
        self.terms.push(LocalTerm {
            end: u32::try_from(self.texts.len()).map_err(io::Error::other)?,
            class,
            hash: TextHash::of(&self.hasher, text),
            mentions,
        });
        Ok(next)
    }
    pub fn encoded(&mut self, term: &EncodedTerm) -> io::Result<u32> {
        self.add(&term.text, term.class, term.mentions)
    }
    pub fn state(&mut self, triple: [u32; 3], graph: Option<u32>) {
        self.rows.push(Row { triple, graph });
    }
    pub(super) fn seal(mut self) -> Arc<Self> {
        self.index = HashMap::new();
        Arc::new(self)
    }
}
impl TextHash {
    pub(super) fn of(hasher: &RandomState, text: &str) -> Self {
        // SipHash: input cannot choose colliding texts.
        Self::from_number(hasher.hash_one(text))
    }
}
