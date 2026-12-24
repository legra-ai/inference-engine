//! Terms and the representatives that replace them.
use super::{
    super::{Env, key::Key},
    Pairs,
    forest::IdMap,
};
use sort_governor::ColumnCursor;
use std::io;

/// Answers for terms in ascending order.
pub(super) struct Lookup(ColumnCursor<[u64; 2], 2, Env>);
impl Lookup {
    pub fn new(renames: &Pairs) -> Self {
        Self(renames.cursor())
    }
    /// The representatives of some terms, in one pass over all of them.
    pub async fn table(renames: &Pairs, mut terms: Vec<u64>) -> io::Result<Table> {
        // bounded: the given terms.
        let mut names = IdMap::default();
        terms.sort_unstable();
        terms.dedup();
        let mut known = Self::new(renames);
        for term in terms {
            names.insert(term, known.of(term).await?);
        }
        Ok(Table { names })
    }
    /// The representative of a term that is not smaller than the last one.
    pub async fn of(&mut self, term: u64) -> io::Result<u64> {
        let known = self.0.seek(&[term, 0]).await?;
        Ok(match known {
            Some([[known, representative], ..]) if *known == term => *representative,
            _ => term,
        })
    }
}

/// Some of the renames, to look up in any order.
#[derive(Default)]
pub(super) struct Table {
    // bounded: `Ranks::table_limit` terms.
    names: IdMap<u64>,
}
impl Table {
    /// The next renames that fit. `None` at the end.
    pub async fn next(
        rows: &mut ColumnCursor<[u64; 2], 2, Env>,
        limit: usize,
    ) -> io::Result<Option<Self>> {
        let mut names = IdMap::default();
        while names.len() < limit {
            let Some(found) = rows.fill().await? else {
                break;
            };
            let count = found.len().min(limit - names.len());
            names.extend(found[..count].iter().map(|[old, new]| (*old, *new)));
            rows.consume(count);
        }
        Ok((!names.is_empty()).then_some(Self { names }))
    }
    pub fn of(&self, term: u64) -> u64 {
        self.names.get(&term).copied().unwrap_or(term)
    }
}
/// Renames the rows of a run, in which neighbours often have the same terms.
pub(super) struct Renaming<'a> {
    table: &'a Table,
    last: [[u64; 2]; 3],
}
impl<'a> Renaming<'a> {
    pub fn new(table: &'a Table) -> Self {
        Self {
            table,
            last: [[0; 2]; 3],
        }
    }
    /// The row with other names, if any of its terms has one.
    pub fn apply(&mut self, key: Key) -> Option<Key> {
        let mut fields = key.fields();
        let mut changed = false;
        for (field, last) in fields.iter_mut().zip(&mut self.last) {
            if last[0] != *field {
                *last = [*field, self.table.of(*field)];
            }
            changed |= last[0] != last[1];
            *field = last[1];
        }
        changed.then(|| Key::pack(fields))
    }
}
