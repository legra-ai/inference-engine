//! The scratch tables of one open write transaction.
use super::{
    index::{Index, Known, Recent},
    log::{Entry, Log},
    row::{Order, Position, RowKey, Selection},
};
use crate::cli::{
    datatypes::Mentions,
    finding::Finding,
    id::{GraphId, ID_BYTES, Id},
};
use redb::{ReadableTable, Table, TableDefinition, WriteTransaction};
use std::{
    io,
    ops::{Bound, Range},
    rc::Rc,
};

const SPO: TableDefinition<RowKey, Position> = TableDefinition::new("spo");
const POS: TableDefinition<RowKey, Position> = TableDefinition::new("pos");
const OSP: TableDefinition<RowKey, Position> = TableDefinition::new("osp");
const IDENTIFIERS: TableDefinition<&str, Id> = TableDefinition::new("term_to_id");
const TERMS: TableDefinition<Id, &str> = TableDefinition::new("id_to_term");
const COMPONENTS: TableDefinition<Id, [Id; 3]> = TableDefinition::new("components");
const ADDED: TableDefinition<RowKey, Position> = TableDefinition::new("added");
const GRAPHS: TableDefinition<GraphId, ()> = TableDefinition::new("graphs");
/// The datatypes that a graph mentions, one bit each.
const DATATYPES: TableDefinition<GraphId, u64> = TableDefinition::new("datatypes");
const FINDINGS: TableDefinition<Finding, ()> = TableDefinition::new("findings");

/// Key order of the index of recent additions. Rules bind the predicate, or the
/// predicate and the object, or nothing.
const ADDED_ORDER: Order = Order::Pos;
/// What outlives a transaction besides its tables.
pub(super) struct Progress {
    recent: Recent,
    texts: Texts,
    last: Entry,
    /// Rows stored so far.
    end: Position,
    /// Where the `spo`, `pos` and `osp` indexes end.
    indexed: [Position; 3],
}
impl Progress {
    pub fn new() -> Self {
        Self {
            recent: Recent::new(),
            texts: Texts::new(),
            last: Entry::default(),
            end: Position::START,
            indexed: [Position::START; 3],
        }
    }
}

type KnownText = (Id, Rc<str>);

/// Texts of terms that were written lately. Most output rows share their
/// predicate and object with many others.
struct Texts {
    // bounded: SLOTS texts of at most LONGEST bytes.
    slots: Box<[Option<KnownText>]>,
}
impl Texts {
    const SLOTS: usize = 4096;
    const LONGEST: usize = 256;
    fn new() -> Self {
        Self {
            slots: vec![None; Self::SLOTS].into_boxed_slice(),
        }
    }
    const fn slot(id: Id) -> usize {
        id.ordinal() as usize % Self::SLOTS
    }
    fn get(&self, id: Id) -> Option<Rc<str>> {
        match &self.slots[Self::slot(id)] {
            Some((known, text)) if *known == id => Some(text.clone()),
            _ => None,
        }
    }
    fn add(&mut self, id: Id, text: &Rc<str>) {
        if text.len() <= Self::LONGEST {
            self.slots[Self::slot(id)] = Some((id, text.clone()));
        }
    }
}

/// An index of only the rows from `start`.
struct Added<'t> {
    start: Position,
    index: Index<'t>,
}
impl Added<'_> {
    fn covers(&self, positions: &Range<Position>) -> bool {
        self.start == positions.start && self.index.end() == positions.end
    }
}

/// Every table, open for as long as its transaction.
///
/// Reads see the transaction's own writes, so rows need no commit to be read
/// back, and `redb` changes the pages of an open transaction in place.
pub(super) struct Tables<'t> {
    recent: Recent,
    texts: Texts,
    /// The `spo`, `pos` and `osp` indexes, each extended when a scan needs it.
    indexes: [Index<'t>; 3],
    log: Log<'t>,
    end: Position,
    /// The rows of one range of positions, for scans of recent additions.
    added: Option<Added<'t>>,
    transaction: &'t WriteTransaction,
    identifiers: Table<'t, &'static str, Id>,
    terms: Table<'t, Id, &'static str>,
    components: Table<'t, Id, [Id; 3]>,
    graphs: Table<'t, GraphId, ()>,
    datatypes: Table<'t, GraphId, u64>,
    findings: Table<'t, Finding, ()>,
}
impl<'t> Tables<'t> {
    pub fn open(transaction: &'t WriteTransaction, progress: Progress) -> io::Result<Self> {
        let [spo, pos, osp] = progress.indexed;
        // An index left by the previous transaction holds unknown positions.
        transaction.delete_table(ADDED).map_err(io::Error::other)?;
        Ok(Self {
            recent: progress.recent,
            texts: progress.texts,
            indexes: [
                Index::open(transaction, SPO, Order::Spo, spo)?,
                Index::open(transaction, POS, Order::Pos, pos)?,
                Index::open(transaction, OSP, Order::Osp, osp)?,
            ],
            log: Log::open(transaction, progress.last)?,
            end: progress.end,
            added: None,
            transaction,
            identifiers: transaction
                .open_table(IDENTIFIERS)
                .map_err(io::Error::other)?,
            terms: transaction.open_table(TERMS).map_err(io::Error::other)?,
            components: transaction
                .open_table(COMPONENTS)
                .map_err(io::Error::other)?,
            graphs: transaction.open_table(GRAPHS).map_err(io::Error::other)?,
            datatypes: transaction
                .open_table(DATATYPES)
                .map_err(io::Error::other)?,
            findings: transaction.open_table(FINDINGS).map_err(io::Error::other)?,
        })
    }

    /// Close every table, before the transaction is committed.
    pub fn close(self) -> Progress {
        Progress {
            recent: self.recent,
            texts: self.texts,
            last: self.log.close(),
            end: self.end,
            indexed: self.indexes.map(|index| index.end()),
        }
    }

    /// The position after the last stored row.
    pub const fn end(&self) -> Position {
        self.end
    }
    pub fn contains(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        let row = RowKey::new(Order::Spo, graph, triple);
        match self.recent.find(&row) {
            Known::Absent => Ok(false),
            Known::Present => Ok(true),
            Known::Unknown => self.index(Order::Spo).contains(row),
        }
    }
    /// Add a row that is absent.
    pub fn insert(&mut self, graph: GraphId, triple: [Id; 3]) -> io::Result<()> {
        let next = self
            .end
            .next()
            .ok_or_else(|| io::Error::other("scratch row count overflow"))?;
        let row = RowKey::new(Order::Spo, graph, triple);
        self.log.append(self.end, row)?;
        self.recent.add(row);
        self.end = next;
        if self.recent.is_full() {
            self.extend(Order::Spo, self.end)?;
        }
        Ok(())
    }
    fn extend(&mut self, order: Order, end: Position) -> io::Result<()> {
        // The log of recent rows is emptied only when the index has them all.
        let end = if order == Order::Spo { self.end } else { end };
        for index in &mut self.indexes {
            if index.order() == order {
                index.extend(&self.log, end)?;
            }
        }
        if order == Order::Spo {
            self.recent.indexed();
        }
        Ok(())
    }

    /// The table to scan for a selection of the rows at `visible` positions, with
    /// every one of them. It can hold other rows too. A scan can continue in
    /// another table than it began: both have its rows in the same order.
    pub fn source(
        &mut self,
        selection: &Selection,
        visible: &Range<Position>,
    ) -> io::Result<&Table<'t, RowKey, Position>> {
        let added = selection.order == ADDED_ORDER
            && match &self.added {
                Some(added) => added.covers(visible),
                None => false,
            };
        // Every round of a run scans its additions once for each rule. They are few
        // compared to the store, but spread over the whole of its indexes.
        let index_added = !selection.selective && visible.start > Position::START;
        if index_added && !added && selection.order == ADDED_ORDER {
            self.index_added(visible)?;
        } else if !added && self.index(selection.order).end() < visible.end {
            self.extend(selection.order, visible.end)?;
        }
        Ok(match &self.added {
            Some(added) if selection.order == ADDED_ORDER && added.covers(visible) => {
                added.index.table()
            }
            _ => self.index(selection.order).table(),
        })
    }
    /// Index the rows at these positions by themselves.
    fn index_added(&mut self, positions: &Range<Position>) -> io::Result<()> {
        if let Some(added) = self.added.take() {
            self.transaction
                .delete_table(added.index.into_table())
                .map_err(io::Error::other)?;
        }
        let mut index = Index::open(self.transaction, ADDED, ADDED_ORDER, positions.start)?;
        index.extend(&self.log, positions.end)?;
        self.added = Some(Added {
            start: positions.start,
            index,
        });
        Ok(())
    }
    fn index(&self, order: Order) -> &Index<'t> {
        let [spo, pos, osp] = &self.indexes;
        match order {
            Order::Spo => spo,
            Order::Pos => pos,
            Order::Osp => osp,
        }
    }

    pub fn identifier(&self, text: &str) -> io::Result<Option<Id>> {
        let found = self.identifiers.get(text).map_err(io::Error::other)?;
        Ok(found.map(|id| id.value()))
    }
    pub fn define(&mut self, id: Id, text: &str) -> io::Result<()> {
        self.identifiers
            .insert(text, id)
            .map_err(io::Error::other)?;
        self.terms.insert(id, text).map_err(io::Error::other)?;
        Ok(())
    }
    pub fn text(&mut self, id: Id) -> io::Result<Rc<str>> {
        if let Some(text) = self.texts.get(id) {
            return Ok(text);
        }
        let text = self
            .terms
            .get(id)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("unknown scratch term identifier"))?;
        let text = Rc::from(text.value());
        self.texts.add(id, &text);
        Ok(text)
    }
    pub fn components(&self, id: Id) -> io::Result<Option<[Id; 3]>> {
        let found = self.components.get(id).map_err(io::Error::other)?;
        Ok(found.map(|components| components.value()))
    }
    pub fn define_components(&mut self, id: Id, components: [Id; 3]) -> io::Result<()> {
        self.components
            .insert(id, components)
            .map_err(io::Error::other)?;
        Ok(())
    }

    pub fn add_graph(&mut self, graph: GraphId) -> io::Result<()> {
        self.graphs.insert(graph, ()).map_err(io::Error::other)?;
        Ok(())
    }
    pub fn mentions(&self, graph: GraphId) -> io::Result<Mentions> {
        let bits = self.datatypes.get(graph).map_err(io::Error::other)?;
        Ok(bits.map_or_else(Mentions::default, |bits| Mentions::from_bits(bits.value())))
    }
    pub fn set_mentions(&mut self, graph: GraphId, mentions: Mentions) -> io::Result<()> {
        self.datatypes
            .insert(graph, mentions.to_bits())
            .map_err(io::Error::other)?;
        Ok(())
    }
    pub fn next_graph(&self, after: Option<GraphId>) -> io::Result<Option<GraphId>> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        let mut graphs = self
            .graphs
            .range((start, Bound::Unbounded))
            .map_err(io::Error::other)?;
        let next = graphs.next().transpose().map_err(io::Error::other)?;
        Ok(next.map(|(graph, _)| graph.value()))
    }

    /// Add a finding, and answer whether it was absent.
    pub fn add_finding(&mut self, finding: Finding) -> io::Result<bool> {
        let known = self
            .findings
            .insert(finding, ())
            .map_err(io::Error::other)?;
        Ok(known.is_none())
    }
    /// The finding after another one, ordered by graph and kind.
    pub fn next_finding(&self, after: Option<Finding>) -> io::Result<Option<Finding>> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        let mut findings = self
            .findings
            .range((start, Bound::Unbounded))
            .map_err(io::Error::other)?;
        let next = findings.next().transpose().map_err(io::Error::other)?;
        Ok(next.map(|(finding, _)| finding.value()))
    }
}
const _: () = assert!(ID_BYTES * 8 < u64::BITS as usize);
