//! The scratch tables of one open write transaction.
use super::row::{Order, Position, RowKey};
use crate::cli::id::{GraphId, ID_BYTES, Id};
use redb::{ReadableTable, Table, TableDefinition, WriteTransaction};
use std::{io, ops::Bound};

const SPO: TableDefinition<RowKey, Position> = TableDefinition::new("spo");
const POS: TableDefinition<RowKey, Position> = TableDefinition::new("pos");
const OSP: TableDefinition<RowKey, Position> = TableDefinition::new("osp");
const IDENTIFIERS: TableDefinition<&str, Id> = TableDefinition::new("term_to_id");
const TERMS: TableDefinition<Id, &str> = TableDefinition::new("id_to_term");
const COMPONENTS: TableDefinition<Id, [Id; 3]> = TableDefinition::new("components");
const GRAPHS: TableDefinition<GraphId, ()> = TableDefinition::new("graphs");

/// Every table, open for as long as its transaction.
///
/// Reads see the transaction's own writes, so rows need no commit to be read
/// back, and `redb` changes the pages of an open transaction in place.
pub(super) struct Tables<'t> {
    spo: Table<'t, RowKey, Position>,
    pos: Table<'t, RowKey, Position>,
    osp: Table<'t, RowKey, Position>,
    identifiers: Table<'t, &'static str, Id>,
    terms: Table<'t, Id, &'static str>,
    components: Table<'t, Id, [Id; 3]>,
    graphs: Table<'t, GraphId, ()>,
}
impl<'t> Tables<'t> {
    pub fn open(transaction: &'t WriteTransaction) -> io::Result<Self> {
        Ok(Self {
            spo: transaction.open_table(SPO).map_err(io::Error::other)?,
            pos: transaction.open_table(POS).map_err(io::Error::other)?,
            osp: transaction.open_table(OSP).map_err(io::Error::other)?,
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
        Ok(())
    }
    pub fn index(&self, order: Order) -> &Table<'t, RowKey, Position> {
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
