//! Reads the members of a list.
#[cfg(feature = "engine")]
use super::Kept;
use crate::reasoning::{Limit, ReasoningError, ReasoningStore, TripleCursor, TripleSource};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Why something that a rule expects to be a list is none.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MalformedList {
    /// A cell has no `rdf:first`, or no `rdf:rest` and is not `rdf:nil`.
    Incomplete,
    /// A cell has several of them that are not known to be equal.
    Ambiguous,
    /// The list comes back to one of its cells.
    Cyclic,
    /// It is a chain of more than 32 properties, or a key of so many for a store that does not
    /// compare the members itself.
    TooLong,
}
impl fmt::Display for MalformedList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Incomplete => "an item or the rest of the list is missing",
            Self::Ambiguous => "an item has several values, or several items follow it",
            Self::Cyclic => "the list comes back to one of its own items",
            Self::TooLong => "more than 32 properties are not supported",
        })
    }
}

/// Properties of a chain, or of a key that is a rule. Every one can multiply the matches, and
/// memory is needed for each.
pub(super) const PROPERTIES: usize = 32;

/// Tells which of several values of a cell are equal, which no rule about lists names.
pub(in crate::reasoning) const SAME_AS: &str = "http://www.w3.org/2002/07/owl#sameAs";

/// What the triples of a list are called.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ListNames<T> {
    pub first: T,
    pub rest: T,
    pub nil: T,
    pub same_as: T,
}
/// A place in a list.
pub(crate) struct Walk<T> {
    next: T,
    /// By Brent's method a list that comes back to a cell reaches this one again.
    mark: T,
    length: usize,
    next_mark: usize,
}
impl<T: Clone + Eq> Walk<T> {
    pub fn new(head: &T) -> Self {
        Self {
            next: head.clone(),
            mark: head.clone(),
            length: 0,
            next_mark: 1,
        }
    }
    /// Another walk from this place on.
    fn again(&self) -> Self {
        Self {
            next: self.next.clone(),
            mark: self.mark.clone(),
            ..*self
        }
    }
    /// The number of members so far.
    pub const fn length(&self) -> usize {
        self.length
    }
    /// Go on to the next cell. `false` if the list is a cycle.
    fn advance(&mut self, rest: T) -> bool {
        self.length += 1;
        let progress = rest != self.mark;
        if self.length == self.next_mark {
            self.mark = rest.clone();
            self.next_mark *= 2;
        }
        self.next = rest;
        progress
    }
}
/// What went wrong with one list, or with the run.
pub(super) enum Failure<E> {
    Malformed(MalformedList),
    Run(ReasoningError<E>),
}
impl<E> From<ReasoningError<E>> for Failure<E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Run(error)
    }
}

/// One view, and what reading it has cost.
pub(super) struct Reading<'a, P: TripleSource> {
    pub view: &'a P,
    pub examined: &'a mut u64,
    pub limit: u64,
    /// The cursors that read the member and the rest of the cell before.
    pub cells: [Option<P::Cursor>; 2],
}
impl<P: TripleSource> Reading<'_, P> {
    pub fn examine(&mut self) -> Result<(), ReasoningError<P::Error>> {
        if *self.examined >= self.limit {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        *self.examined += 1;
        Ok(())
    }
    pub async fn rows(
        &mut self,
        pattern: [Option<&P::Term>; 3],
    ) -> Result<P::Cursor, ReasoningError<P::Error>> {
        let rows = self.view.scan(pattern.map(|term| term.cloned())).await;
        rows.map_err(ReasoningError::Storage)
    }
    pub async fn next(
        &mut self,
        rows: &mut P::Cursor,
    ) -> Result<Option<[P::Term; 3]>, ReasoningError<P::Error>> {
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        if row.is_some() {
            self.examine()?;
            crate::cooperative::checkpoint(*self.examined).await;
        }
        Ok(row)
    }
}

impl<T: Clone + Eq + Send + Sync> ListNames<T> {
    /// Values of one cell that are compared with each other.
    const VALUES: usize = 64;

    pub async fn resolve<S>(store: &mut S) -> Result<Self, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
        let mut term = async |iri: String| {
            let term = store.resolve_iri(&iri).await;
            term.map_err(ReasoningError::Storage)
        };
        Ok(Self {
            first: term(format!("{RDF}first")).await?,
            rest: term(format!("{RDF}rest")).await?,
            nil: term(format!("{RDF}nil")).await?,
            same_as: term(SAME_AS.to_owned()).await?,
        })
    }
    /// The next member, or `None` after the last one.
    pub(super) async fn next<P>(
        &self,
        reading: &mut Reading<'_, P>,
        walk: &mut Walk<T>,
    ) -> Result<Option<T>, Failure<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        if walk.next == self.nil {
            return Ok(None);
        }
        let member = self.value(reading, &walk.next, 0).await?;
        let rest = self.value(reading, &walk.next, 1).await?;
        if !walk.advance(rest) {
            return Err(Failure::Malformed(MalformedList::Cyclic));
        }
        Ok(Some(member))
    }
    /// The member of a cell, or with `part` 1 the cell after it. Of several values that are
    /// equal, it is the one that all others are stated to equal: a representative, if there
    /// is one.
    async fn value<P>(
        &self,
        reading: &mut Reading<'_, P>,
        cell: &T,
        part: usize,
    ) -> Result<T, Failure<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        let property = [&self.first, &self.rest][part];
        let pattern = [Some(cell.clone()), Some(property.clone()), None];
        let mut rows = match reading.cells[part].take() {
            Some(previous) => reading.view.scan_again(previous, pattern).await,
            None => reading.view.scan(pattern).await,
        }
        .map_err(ReasoningError::Storage)?;
        // bounded: VALUES terms.
        let mut values = Vec::new();
        while let Some([_, _, value]) = reading.next(&mut rows).await? {
            if values.len() == Self::VALUES {
                return Err(Failure::Malformed(MalformedList::Ambiguous));
            }
            values.push(value);
        }
        reading.cells[part] = Some(rows);
        if values.len() < 2 {
            let missing = Failure::Malformed(MalformedList::Incomplete);
            return values.pop().ok_or(missing);
        }
        for value in &values {
            if self.represents(reading, value, &values).await? {
                return Ok(value.clone());
            }
        }
        Err(Failure::Malformed(MalformedList::Ambiguous))
    }
    async fn represents<P>(
        &self,
        reading: &mut Reading<'_, P>,
        value: &T,
        values: &[T],
    ) -> Result<bool, ReasoningError<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        for other in values.iter().filter(|other| *other != value) {
            let fact = [Some(other), Some(&self.same_as), Some(value)];
            let mut rows = reading.rows(fact).await?;
            if reading.next(&mut rows).await?.is_none() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The members of a list that was read to its end once.
pub(crate) struct ListedMembers<T> {
    /// The first ones.
    // bounded: FEW members.
    few: std::vec::IntoIter<T>,
    /// Where the others are.
    others: Walk<T>,
    length: usize,
}
impl<T> ListedMembers<T> {
    pub const fn length(&self) -> usize {
        self.length
    }
}

/// Reads lists from a view.
pub(crate) struct ListReader<'a, P: TripleSource> {
    names: ListNames<P::Term>,
    view: &'a P,
    examined: u64,
    cells: [Option<P::Cursor>; 2],
}
impl<'a, P: TripleSource> ListReader<'a, P> {
    /// Members that are kept while the end of a list is looked for. The others are read
    /// again.
    const FEW: usize = 1024;

    pub const fn new(view: &'a P, names: ListNames<P::Term>) -> Self {
        Self {
            names,
            view,
            examined: 0,
            cells: [None, None],
        }
    }
    /// Rows that were read.
    pub const fn examined(&self) -> u64 {
        self.examined
    }
    async fn step(
        &mut self,
        walk: &mut Walk<P::Term>,
    ) -> Result<Result<Option<P::Term>, MalformedList>, ReasoningError<P::Error>> {
        let mut reading = Reading {
            view: self.view,
            examined: &mut self.examined,
            limit: u64::MAX,
            cells: self.cells.each_mut().map(Option::take),
        };
        let read = self.names.next(&mut reading, walk).await;
        self.cells = reading.cells;
        match read {
            Ok(member) => Ok(Ok(member)),
            Err(Failure::Malformed(reason)) => Ok(Err(reason)),
            Err(Failure::Run(error)) => Err(error),
        }
    }
    /// The members of a list, or why it is none.
    pub async fn members(
        &mut self,
        head: &P::Term,
    ) -> Result<Result<ListedMembers<P::Term>, MalformedList>, ReasoningError<P::Error>> {
        let mut walk = Walk::new(head);
        // bounded: FEW members.
        let mut few = Vec::new();
        let mut others = None;
        loop {
            if few.len() == Self::FEW && others.is_none() {
                others = Some(walk.again());
            }
            match self.step(&mut walk).await? {
                Err(reason) => return Ok(Err(reason)),
                Ok(None) => break,
                Ok(Some(member)) if others.is_none() => few.push(member),
                Ok(Some(_)) => {}
            }
        }
        Ok(Ok(ListedMembers {
            few: few.into_iter(),
            length: walk.length(),
            others: others.unwrap_or(walk),
        }))
    }
    /// The next member of a list.
    pub async fn next(
        &mut self,
        members: &mut ListedMembers<P::Term>,
    ) -> Result<Option<P::Term>, ReasoningError<P::Error>> {
        if let Some(member) = members.few.next() {
            return Ok(Some(member));
        }
        let member = self.step(&mut members.others).await?;
        Ok(member.unwrap_or_else(|_| unreachable!("the view of the list does not change")))
    }
    /// The properties of a key. `None` if the list is malformed.
    ///
    /// # Errors
    /// Any failure of the store, and more members than fit in memory.
    #[cfg(feature = "engine")]
    pub async fn properties(
        &mut self,
        head: &P::Term,
    ) -> Result<Option<Vec<P::Term>>, ReasoningError<P::Error>> {
        let mut walk = Walk::new(head);
        // bounded: as `Kept` limits the members of all other lists.
        let mut properties = Vec::new();
        loop {
            match self.step(&mut walk).await? {
                Ok(None) => return Ok(Some(properties)),
                Ok(Some(property)) => {
                    properties.push(property);
                    Kept::<P::Term>::check(properties.len())?;
                }
                Err(_) => return Ok(None),
            }
        }
    }
}
