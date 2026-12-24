//! The representatives of a graph.
use super::{
    super::{Env, run::Keys},
    Pairs,
    renames::{Lookup, Table},
};
use crate::{engine::id::Id, reasoning::EqualityVocabulary};
use sort_governor::ColumnSession;
use std::{io, sync::Arc};

/// What a graph remembers about equal terms.
#[derive(Default)]
pub(in crate::engine::store) struct Classes {
    /// Each term that has another one as its representative, with that.
    renames: Option<Pairs>,
    /// The statements of the input, before any term was replaced.
    // bounded: some for each power of four of the rows.
    pub asserted: Arc<[Keys]>,
    /// Whether some equalities of the input are not among the rows, because they cannot be.
    pub contradicted: bool,
    /// Each cause with the names that it made equal, for a notice. `None` until there
    /// are some.
    caused: Option<ColumnSession<[u64; 2], 2, Env>>,
    /// Whether literals with one value were made equal.
    valued: bool,
    /// The names that the rules read, once some names were made equal.
    pub(super) vocabulary: Option<EqualityVocabulary<Id>>,
}
impl Classes {
    pub fn new(asserted: Vec<Keys>) -> Self {
        Self {
            renames: None,
            asserted: asserted.into(),
            contradicted: false,
            caused: None,
            valued: false,
            vocabulary: None,
        }
    }
    pub async fn representative(&self, term: Id) -> io::Result<Id> {
        let Some(renames) = &self.renames else {
            return Ok(term);
        };
        let term = term.number();
        let mut rows = renames.range([term, 0]..=[term, u64::MAX]);
        let known = rows.fill().await?.map(|rows| rows[0][1]);
        Ok(Id::from_number(known.unwrap_or(term)))
    }
    /// Replace terms by their representatives, in one pass over all of them.
    pub async fn rename_all(&self, terms: &mut [u64]) -> io::Result<()> {
        let names = self.representatives(terms.to_vec()).await?;
        for term in terms {
            *term = names.of(*term);
        }
        Ok(())
    }
    /// The representatives of some terms, in one pass over all of them.
    pub(super) async fn representatives(&self, terms: Vec<u64>) -> io::Result<Table> {
        match &self.renames {
            Some(renames) => Lookup::table(renames, terms).await,
            None => Ok(Table::default()),
        }
    }
    /// Whether literals still have to be compared by their values. It is `true` once, since
    /// rules make no new literals.
    pub(super) const fn begin_values(&mut self) -> bool {
        !std::mem::replace(&mut self.valued, true)
    }
    /// Add names that properties made equal in one step.
    pub(super) fn add_caused(&mut self, env: &Arc<Env>, names: Pairs) {
        if !names.is_empty() {
            let caused = self.caused.get_or_insert_with(|| env.sort_few());
            caused.push_run(names);
        }
    }
    /// Each cause of equal names, with those names.
    pub async fn take_caused(&mut self) -> io::Result<Option<Pairs>> {
        match self.caused.take() {
            Some(caused) => Ok(Some(caused.finish().await?)),
            None => Ok(None),
        }
    }
    pub(super) const fn renames(&self) -> Option<&Pairs> {
        self.renames.as_ref()
    }
    /// Add the renames of one step. `limit` terms are in memory at a time.
    pub(super) async fn add(
        &mut self,
        env: &Arc<Env>,
        step: &Pairs,
        limit: usize,
    ) -> io::Result<()> {
        if let Some(mut known) = self.renames.take() {
            let mut rows = step.cursor();
            while let Some(table) = Table::next(&mut rows, limit).await? {
                known = Self::rename(env, &known, &table).await?;
            }
            let mut all = env.sort();
            all.push_run(known);
            all.push_run(step.clone());
            self.renames = Some(all.finish().await?);
        } else if !step.is_empty() {
            self.renames = Some(step.clone());
        }
        Ok(())
    }
    /// Give known members the new names of their representatives.
    async fn rename(env: &Arc<Env>, known: &Pairs, table: &Table) -> io::Result<Pairs> {
        let mut renamed = env.sort();
        let mut rows = known.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[term, name]| [*term, table.of(*name)]);
            // bounded: one block of rows.
            renamed.extend(&rows.collect::<Vec<_>>()).await?;
        }
        Ok(renamed.finish().await?)
    }
    /// The members of each class with more than one, after their representative, which
    /// is one of them.
    pub(super) async fn members(&self, env: &Arc<Env>) -> io::Result<Pairs> {
        let mut members = env.sort();
        if let Some(renames) = &self.renames {
            let mut rows = renames.cursor();
            while let Some(rows) = rows.next().await? {
                let rows = rows
                    .iter()
                    .flat_map(|[term, name]| [[*name, *term], [*name; 2]]);
                // bounded: two for each row of one block.
                members.extend(&rows.collect::<Vec<_>>()).await?;
            }
        }
        Ok(members.finish().await?)
    }
}
