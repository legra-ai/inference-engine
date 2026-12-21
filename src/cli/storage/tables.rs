//! The scratch tables of one open write transaction.
use super::row::{Order, Position, RowKey, Selection};
use crate::cli::id::{GraphId, ID_BYTES, Id};
use redb::{ReadableTable, Table, TableDefinition, WriteTransaction};
use std::{
    io,
    ops::{Bound, Range},
};

const SPO: TableDefinition<RowKey, Position> = TableDefinition::new("spo");
const POS: TableDefinition<RowKey, Position> = TableDefinition::new("pos");
const OSP: TableDefinition<RowKey, Position> = TableDefinition::new("osp");
const IDENTIFIERS: TableDefinition<&str, Id> = TableDefinition::new("term_to_id");
const TERMS: TableDefinition<Id, &str> = TableDefinition::new("id_to_term");
const COMPONENTS: TableDefinition<Id, [Id; 3]> = TableDefinition::new("components");
const ROWS: TableDefinition<Position, RowKey> = TableDefinition::new("rows");
const ADDED: TableDefinition<RowKey, Position> = TableDefinition::new("added");
const GRAPHS: TableDefinition<GraphId, ()> = TableDefinition::new("graphs");

/// Key order of the index of recent additions. Rules bind the predicate, or the
/// predicate and the object, or nothing.
const ADDED_ORDER: Order = Order::Pos;
/// Rows sorted in memory before they are added to that index.
const SORTED_ROWS: usize = 64 * 1024;

struct Added<'t> {
    positions: Range<Position>,
    table: Table<'t, RowKey, Position>,
}

/// Every table, open for as long as its transaction.
///
/// Reads see the transaction's own writes, so rows need no commit to be read
/// back, and `redb` changes the pages of an open transaction in place.
pub(super) struct Tables<'t> {
    spo: Table<'t, RowKey, Position>,
    pos: Table<'t, RowKey, Position>,
    osp: Table<'t, RowKey, Position>,
    /// Rows in the order of insertion, in `spo` key order each.
    rows: Table<'t, Position, RowKey>,
    /// The rows of one range of positions, for scans of recent additions.
    added: Option<Added<'t>>,
    transaction: &'t WriteTransaction,
    identifiers: Table<'t, &'static str, Id>,
    terms: Table<'t, Id, &'static str>,
    components: Table<'t, Id, [Id; 3]>,
    graphs: Table<'t, GraphId, ()>,
}
impl<'t> Tables<'t> {
    pub fn open(transaction: &'t WriteTransaction) -> io::Result<Self> {
        // An index left by the previous transaction holds unknown positions.
        transaction.delete_table(ADDED).map_err(io::Error::other)?;
        Ok(Self {
            spo: transaction.open_table(SPO).map_err(io::Error::other)?,
            pos: transaction.open_table(POS).map_err(io::Error::other)?,
            osp: transaction.open_table(OSP).map_err(io::Error::other)?,
            rows: transaction.open_table(ROWS).map_err(io::Error::other)?,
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
        })
    }

    pub fn contains(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        let row = RowKey::new(Order::Spo, graph, triple);
        Ok(self.spo.get(row).map_err(io::Error::other)?.is_some())
    }
    /// Add a row that is absent.
    pub fn insert(&mut self, graph: GraphId, triple: [Id; 3], at: Position) -> io::Result<()> {
        for (order, table) in [
            (Order::Spo, &mut self.spo),
            (Order::Pos, &mut self.pos),
            (Order::Osp, &mut self.osp),
        ] {
            table
                .insert(RowKey::new(order, graph, triple), at)
                .map_err(io::Error::other)?;
        }
        self.rows
            .insert(at, RowKey::new(Order::Spo, graph, triple))
            .map_err(io::Error::other)?;
        Ok(())
    }
    /// The table to scan for a selection of the rows at `visible` positions. It
    /// can hold other rows too. Either choice has the same rows in the same order,
    /// so a scan can move from one to the other.
    pub fn source(
        &self,
        selection: &Selection,
        visible: &Range<Position>,
    ) -> &Table<'t, RowKey, Position> {
        match (&self.added, selection.order) {
            (Some(added), ADDED_ORDER) if added.positions == *visible => &added.table,
            (_, order) => self.index(order),
        }
    }
    /// Index the rows at these positions by themselves.
    ///
    /// Every round of a run scans its additions once for each rule. They are few
    /// compared to the store, but spread over the whole of its indexes.
    pub fn index_added(&mut self, positions: &Range<Position>) -> io::Result<()> {
        if let Some(added) = self.added.take() {
            if added.positions == *positions {
                self.added = Some(added);
                return Ok(());
            }
            self.transaction
                .delete_table(added.table)
                .map_err(io::Error::other)?;
        }
        let mut table = self
            .transaction
            .open_table(ADDED)
            .map_err(io::Error::other)?;
        let mut rows = self
            .rows
            .range(positions.start..positions.end)
            .map_err(io::Error::other)?;
        // bounded: SORTED_ROWS fixed-size rows. Sorting them only makes the writes
        // to the index local.
        let mut sorted = Vec::with_capacity(SORTED_ROWS);
        loop {
            for row in rows.by_ref().take(SORTED_ROWS) {
                let (at, row) = row.map_err(io::Error::other)?;
                let row = row.value().reordered(Order::Spo, ADDED_ORDER);
                sorted.push((row, at.value()));
            }
            if sorted.is_empty() {
                break;
            }
            sorted.sort_unstable();
            for (row, at) in sorted.drain(..) {
                table.insert(row, at).map_err(io::Error::other)?;
            }
        }
        drop(rows);
        self.added = Some(Added {
            positions: positions.clone(),
            table,
        });
        Ok(())
    }
    fn index(&self, order: Order) -> &Table<'t, RowKey, Position> {
        match order {
            Order::Spo => &self.spo,
            Order::Pos => &self.pos,
            Order::Osp => &self.osp,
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
    pub fn text(&self, id: Id) -> io::Result<String> {
        let text = self
            .terms
            .get(id)
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("unknown scratch term identifier"))?;
        Ok(text.value().to_owned())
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
    pub fn next_graph(&self, after: Option<GraphId>) -> io::Result<Option<GraphId>> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        let mut graphs = self
            .graphs
            .range((start, Bound::Unbounded))
            .map_err(io::Error::other)?;
        let next = graphs.next().transpose().map_err(io::Error::other)?;
        Ok(next.map(|(graph, _)| graph.value()))
    }
}
const _: () = assert!(ID_BYTES * 8 < u64::BITS as usize);
