//! Expressions of constraints that are ready to run, and for which nodes they give `true`.
use super::{expressions::PlannedFailure, output::Rows};
use crate::{
    engine::store::{Env, solutions::PreparedQuery},
    shacl::CalculatedList,
};
use sort_governor::{ColumnCursor, ColumnSession};
use std::{collections::HashMap, io, sync::Arc};

/// The expression of a constraint, as queries.
#[derive(Debug)]
pub(super) struct PlannedList {
    /// Each gives nodes of the part with this number.
    // bounded: by the size of one expression, as the other one.
    pub parts: Vec<(u64, PreparedQuery)>,
    pub failures: Vec<PlannedFailure>,
    is_whole: bool,
}
impl PlannedList {
    pub fn new(list: &CalculatedList) -> io::Result<Self> {
        let prebound = CalculatedList::prebound();
        let parts = list.parts.iter().map(|(part, query)| {
            let query = PreparedQuery::new(query, &prebound).map_err(io::Error::other)?;
            Ok::<_, io::Error>((*part as u64, query))
        });
        let failures = list.failures.iter();
        let failures = failures.map(|one| PlannedFailure::new(one, &prebound));
        Ok(Self {
            parts: parts.collect::<Result<_, _>>()?,
            failures: failures.collect::<Result<_, _>>()?,
            is_whole: list.is_whole,
        })
    }
    pub fn queries(&self) -> impl Iterator<Item = &PreparedQuery> {
        let failures = self.failures.iter().map(|one| &one.query);
        failures.chain(self.parts.iter().map(|(_, query)| query))
    }
    /// For the place of a start, a part, and a node of it. Queries find a node of a part in
    /// several ways, unless the only one gives the list as it is.
    pub fn session(&self, env: &Arc<Env>) -> ColumnSession<[u64; 3], 3, Env> {
        match self.is_whole {
            true => env.sort_all(),
            false => env.sort_few(),
        }
    }
}
/// Reads the places for which the list of nodes is one `true`.
pub(super) struct OnlyTrue<'p> {
    rows: ColumnCursor<[u64; 3], 3, Env>,
    truth: &'p HashMap<u64, bool>,
    /// The last place, and whether that is so as far as it was read.
    last: Option<(u64, bool)>,
}
impl<'p> OnlyTrue<'p> {
    pub fn new(rows: &Rows<3>, truth: &'p HashMap<u64, bool>) -> Self {
        Self {
            rows: rows.cursor(),
            truth,
            last: None,
        }
    }
    // bounded: one block of rows.
    pub async fn next(&mut self) -> io::Result<Option<Vec<u64>>> {
        let good = |(place, is_true): (u64, bool)| is_true.then_some(place);
        let Some(rows) = self.rows.next().await? else {
            return Ok(self.last.take().and_then(good).map(|place| vec![place]));
        };
        let mut found = Vec::new();
        for [place, _, node] in rows {
            match &mut self.last {
                // This is the second node.
                Some((last, is_true)) if last == place => *is_true = false,
                last => {
                    let is_true = self.truth.get(node) == Some(&true);
                    found.extend(last.replace((*place, is_true)).and_then(good));
                }
            }
        }
        Ok(Some(found))
    }
}
