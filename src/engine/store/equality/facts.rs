//! Reads the facts of a graph for the rules that make terms equal.
use super::{
    super::{
        key::{Key, KeyRange, Order},
        pattern::PatternCursor,
        run::{Copied, KeyCursor, Run},
    },
    candidates::Candidates,
};
use crate::{
    engine::id::Id,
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
}

/// The values that one property has for a term, over all runs of a graph. In the order
/// [`Order::Pso`] the terms are subjects, and in [`Order::Pos`] they are objects.
pub(super) struct Values {
    range: KeyRange,
    property: u64,
    // bounded: one per run.
    runs: Vec<KeyCursor>,
    term: u64,
    /// The run that is being read.
    next: usize,
}
impl Values {
    pub async fn open(facts: &Candidates, property: Id, order: Order) -> io::Result<Self> {
        let property = property.number();
        let range = KeyRange::prefix(&[property]);
        let copied = Copied {
            order,
            // The order of the runs themselves needs no copy.
            predicate: (order != Order::Pos).then_some(property),
        };
        let mut runs = Vec::with_capacity(facts.all.len());
        for run in &facts.all {
            let keys = run.ordered(facts.env(), copied).await?;
            runs.push(keys.range(range));
        }
        Ok(Self {
            range,
            property,
            runs,
            term: 0,
            next: 0,
        })
    }
    /// Turn to a term. It is fast if terms come in ascending order.
    pub fn turn_to(&mut self, term: u64) {
        // The values of the same term were read as well.
        if term <= self.term {
            for run in &mut self.runs {
                run.restart(self.range);
            }
        }
        self.term = term;
        self.next = 0;
    }
    /// Replace `values` by some further values of the term. `false` after the last ones.
    pub async fn next(&mut self, values: &mut Vec<u64>) -> io::Result<bool> {
        values.clear();
        let start = Key::pack([self.property, self.term, 0]);
        while let Some(run) = self.runs.get_mut(self.next) {
            // A block that has more of them is followed by one that starts with them.
            let rows = match run.fill().await? {
                Some(rows) if rows[0] >= start => Some(rows),
                Some(_) => run.seek(&start).await?,
                None => None,
            };
            let count = rows.map_or(0, |rows| {
                let mine = rows.partition_point(|key| key.fields()[1] == self.term);
                values.extend(rows[..mine].iter().map(|key| key.fields()[2]));
                mine
            });
            if count == 0 {
                self.next += 1;
                continue;
            }
            run.consume(count);
            return Ok(true);
        }
        Ok(false)
    }
}

/// Where members of a class are found.
struct Source {
    run: Arc<Run>,
    /// A property that they have, or `None` if they are found by their type.
    property: Option<Id>,
}
/// The members of a class for which something is to be done.
pub(super) struct Members<'a> {
    facts: &'a Candidates,
    class: Id,
    // bounded: one per run for each property of a key and for the type.
    sources: std::vec::IntoIter<Source>,
    rows: Option<KeyCursor>,
    /// Asked if members are found by a property.
    membership: Option<Membership>,
}
impl<'a> Members<'a> {
    /// All of them. A member can come once for each run.
    pub fn all(facts: &'a Candidates, class: Id) -> Self {
        let sources = facts.all.iter().map(|run| Source {
            run: run.clone(),
            property: None,
        });
        Self::new(facts, class, sources.collect())
    }
    /// Those that are new, or for which a value of one of the properties is. The same
    /// member can come several times.
    pub fn changed(facts: &'a Candidates, class: Id, properties: &[Id]) -> Self {
        let kinds = || std::iter::once(None).chain(properties.iter().copied().map(Some));
        let sources = facts.added.iter().flat_map(|run| {
            kinds().map(|property| Source {
                run: run.clone(),
                property,
            })
        });
        Self::new(facts, class, sources.collect())
    }
    fn new(facts: &'a Candidates, class: Id, sources: Vec<Source>) -> Self {
        Self {
            facts,
            class,
            sources: sources.into_iter(),
            rows: None,
            membership: None,
        }
    }
    /// Replace `members` by some further ones, in ascending order. `false` after the last
    /// ones.
    pub async fn next(&mut self, members: &mut Vec<u64>) -> io::Result<bool> {
        members.clear();
        loop {
            let Some(rows) = &mut self.rows else {
                if !self.open().await? {
                    return Ok(false);
                }
                continue;
            };
            let field = if self.membership.is_some() { 1 } else { 2 };
            match rows.next().await? {
                None => self.rows = None,
                Some(rows) => {
                    members.extend(rows.iter().map(|key| key.fields()[field]));
                    members.dedup();
                    if let Some(membership) = &mut self.membership {
                        membership.keep(self.class.number(), members).await?;
                    }
                    return Ok(true);
                }
            }
        }
    }
    async fn open(&mut self) -> io::Result<bool> {
        let Some(Source { run, property }) = self.sources.next() else {
            return Ok(false);
        };
        let Some(property) = property else {
            let of_class = [self.facts.vocabulary.rdf_type, self.class].map(Id::number);
            self.membership = None;
            self.rows = Some(run.keys.range(KeyRange::prefix(&of_class)));
            return Ok(true);
        };
        let property = property.number();
        let range = KeyRange::prefix(&[property]);
        if run.keys.estimate(range) > 0 {
            let copied = Copied {
                order: Order::Pso,
                predicate: Some(property),
            };
            let keys = run.ordered(self.facts.env(), copied).await?;
            self.membership = Some(Membership::new(self.facts));
            self.rows = Some(keys.range(range));
        }
        Ok(true)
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
    /// Leave out the terms that are no members. They have to be in ascending order.
    pub async fn keep(&mut self, class: u64, terms: &mut Vec<u64>) -> io::Result<()> {
        let mut kept = 0;
        for place in 0..terms.len() {
            if self.has(class, terms[place]).await? {
                terms[kept] = terms[place];
                kept += 1;
            }
        }
        terms.truncate(kept);
        Ok(())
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
