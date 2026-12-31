//! The representatives of a graph.
use super::{
    super::{Env, run::Keys},
    Asked, Pairs,
    renames::{Lookup, Table},
    standing::GraphLiterals,
};
use crate::{engine::id::Id, reasoning::EqualityVocabulary};
use sort_governor::ColumnSession;
use std::{collections::BTreeSet, io, sync::Arc};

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
    /// Up to where in the dictionary literals with one value were made equal.
    valued: u64,
    /// The literals of the graph, once a rule calculates some.
    pub(super) literals: Option<GraphLiterals>,
    /// The names that the rules read, once some names were made equal.
    pub(super) vocabulary: Option<EqualityVocabulary<Id>>,
    /// Which of the literals that rules name the graph has.
    pub(super) asked: Arc<Asked>,
}
impl Classes {
    pub fn new(asserted: Vec<Keys>) -> Self {
        Self {
            renames: None,
            asserted: asserted.into(),
            contradicted: false,
            caused: None,
            valued: 0,
            literals: None,
            vocabulary: None,
            asked: Arc::default(),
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
    /// Whether literals before this place in the dictionary still have to be compared by
    /// their values. Rules can calculate new ones.
    pub(super) const fn begin_values(&mut self, end: u64) -> bool {
        std::mem::replace(&mut self.valued, end) < end
    }
    /// The same pairs with the representatives, without those that are equal already.
    pub(super) async fn represented(&self, env: &Arc<Env>, pairs: Pairs) -> io::Result<Pairs> {
        if self.renames.is_none() {
            return Ok(pairs);
        }
        let mut represented = env.sort();
        let mut rows = pairs.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: two for each row of one block.
            let mut terms = rows.as_flattened().to_vec();
            self.rename_all(&mut terms).await?;
            let (pairs, _) = terms.as_chunks::<2>();
            let pairs = pairs.iter().filter(|[a, b]| a != b).copied();
            represented.extend(&pairs.collect::<Vec<_>>()).await?;
        }
        Ok(represented.finish().await?)
    }
    /// Whose literals these are: a draft shows which ones its graph gets.
    pub fn share_asked(&mut self, asked: Arc<Asked>) {
        asked.begin_draft();
        self.asked = asked;
    }
    pub const fn asked(&self) -> &Arc<Asked> {
        &self.asked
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
    pub(in crate::engine::store) const fn renames(&self) -> Option<&Pairs> {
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
    /// The members of each class without these literals, which the graph does not have. One of
    /// them can still be the representative.
    pub(super) async fn members_without(
        &self,
        env: &Arc<Env>,
        absent: &BTreeSet<u64>,
    ) -> io::Result<Pairs> {
        let all = self.members(env).await?;
        if absent.is_empty() {
            return Ok(all);
        }
        let mut members = env.sort();
        let mut rows = all.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().filter(|[_, term]| !absent.contains(term));
            // bounded: one block of rows.
            members.extend(&rows.copied().collect::<Vec<_>>()).await?;
        }
        Ok(members.finish().await?)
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
