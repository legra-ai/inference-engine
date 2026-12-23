//! Reads the facts of a graph for the rules that make terms equal.
use super::{
    super::{
        key::{Key, KeyRange},
        pattern::PatternCursor,
        run::{KeyCursor, Run},
    },
    candidates::Candidates,
};
use crate::{
    cli::id::Id,
    reasoning::{TripleCursor, TripleSource},
};
use std::{io, sync::Arc};

/// The rows of a pattern, one at a time.
pub(super) struct Facts {
    source: PatternCursor,
    // bounded: the rows of one block.
    rows: Vec<[Id; 3]>,
    next: usize,
}
impl Facts {
    const fn new(source: PatternCursor) -> Self {
        Self {
            source,
            rows: Vec::new(),
            next: 0,
        }
    }
}
impl TripleCursor for Facts {
    type Term = Id;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[Id; 3]>> {
        while self.next == self.rows.len() {
            self.next = 0;
            if !self.source.next(&mut self.rows).await? {
                self.rows.clear();
                return Ok(None);
            }
        }
        self.next += 1;
        Ok(Some(self.rows[self.next - 1]))
    }
}
impl TripleSource for Candidates {
    type Term = Id;
    type Error = io::Error;
    type Cursor = Facts;
    async fn scan(&self, pattern: [Option<Id>; 3]) -> io::Result<Facts> {
        let source = PatternCursor::new(self.env(), self.all.clone(), pattern);
        Ok(Facts::new(source))
    }
    async fn scan_again(&self, previous: Facts, pattern: [Option<Id>; 3]) -> io::Result<Facts> {
        let source = previous.source.again(self.all.clone(), pattern).await?;
        Ok(Facts::new(source))
    }
}
impl Candidates {
    /// Whether some rows were added that start with these fields of a [`Key`]. It can be
    /// `true` by mistake, but never `false`.
    pub fn may_add(&self, prefix: &[Id]) -> bool {
        // bounded: the fields of a row.
        let prefix: Vec<_> = prefix.iter().map(|term| term.number()).collect();
        let range = KeyRange::prefix(&prefix);
        self.added.iter().any(|run| run.keys.estimate(range) > 0)
    }
    /// The members of a class.
    pub async fn members(&self, class: Id) -> io::Result<Facts> {
        let rdf_type = self.vocabulary.rdf_type;
        self.scan([None, Some(rdf_type), Some(class)]).await
    }
}

/// The values of one property after the other, each for terms in ascending order.
pub(super) struct Values<'a> {
    facts: &'a Candidates,
    last: Option<Facts>,
}
impl<'a> Values<'a> {
    pub const fn new(facts: &'a Candidates) -> Self {
        Self { facts, last: None }
    }
    pub async fn of(&mut self, subject: Id, property: Id) -> io::Result<&mut Facts> {
        let pattern = [Some(subject), Some(property), None];
        let rows = match self.last.take() {
            Some(last) => self.facts.scan_again(last, pattern).await?,
            None => self.facts.scan(pattern).await?,
        };
        Ok(self.last.insert(rows))
    }
}

/// Tells whether terms are members of classes, asked in the order of classes and terms.
pub(super) struct Membership {
    rdf_type: Id,
    // bounded: one per run.
    runs: Vec<KeyCursor>,
}
impl Membership {
    pub fn new(facts: &Candidates) -> Self {
        let rdf_type = facts.vocabulary.rdf_type;
        let range = KeyRange::prefix(&[rdf_type.number()]);
        let cursor = |run: &Arc<Run>| run.keys.range(range);
        Self {
            rdf_type,
            runs: facts.all.iter().map(cursor).collect(),
        }
    }
    pub async fn has(&mut self, class: u64, term: u64) -> io::Result<bool> {
        let wanted = Key::pack([self.rdf_type.number(), class, term]);
        for run in &mut self.runs {
            if let Some(rows) = run.seek(&wanted).await?
                && rows[0] == wanted
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
