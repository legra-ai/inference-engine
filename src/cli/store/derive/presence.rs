//! The runs of a round, and which of them have rows for a premise.
use super::{
    super::{
        key::KeyRange,
        relation::View,
        run::{Keys, Run},
    },
    lookup::Cursors,
};
use std::{collections::HashMap, io, sync::Arc};

/// Some runs of a round, each with rows that no other one has.
pub(super) type Sources = Arc<[Arc<Run>]>;

/// Which rows of the graph a premise reads.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Age {
    /// The rows that every rule has read before.
    Old,
    Added,
    All,
}
/// The runs of a round, by when they were added.
pub(super) struct Runs {
    current: Sources,
    /// The runs that every rule has read before, if there are any.
    old: Option<Sources>,
    added: Sources,
    /// About how many rows of these ages are in a range: zero only if there is none.
    // bounded: three for each premise of the finite rules.
    known: HashMap<(Age, [u128; 2]), u64>,
    cursors: Cursors,
}
impl Runs {
    pub fn new(view: &View, earlier: Option<&View>) -> Self {
        Self {
            current: view.runs().into(),
            old: earlier.map(|earlier| view.before(earlier).into()),
            added: earlier
                .map_or_else(|| view.runs(), |earlier| view.added(earlier))
                .into(),
            known: HashMap::new(),
            cursors: Cursors::default(),
        }
    }
    /// Whether every rule has read some rows before.
    pub const fn has_old(&self) -> bool {
        self.old.is_some()
    }
    /// What a premise reads in the join for the added rows of another one: the ones
    /// before that read the earlier rows, and the ones after it all, so that no
    /// combination is found twice.
    const fn age(&self, premise: usize, added: usize) -> Age {
        if self.old.is_none() || premise > added {
            Age::All
        } else if premise == added {
            Age::Added
        } else {
            Age::Old
        }
    }
    fn aged(&self, age: Age) -> &Sources {
        match (age, &self.old) {
            (Age::Added, _) => &self.added,
            (Age::Old, Some(old)) => old,
            (Age::Old | Age::All, _) => &self.current,
        }
    }
    pub fn of(&self, premise: usize, added: usize) -> &Sources {
        self.aged(self.age(premise, added))
    }
    /// About how many rows of a range a premise reads, and `None` if there is none.
    /// A rule with such a premise has no match in this round, whatever its other
    /// premises have. This is asked again in each round.
    pub async fn rows(
        &mut self,
        (premise, added): (usize, usize),
        range: KeyRange,
    ) -> io::Result<Option<u64>> {
        let age = self.age(premise, added);
        let asked = (age, [range.first.number(), range.last.number()]);
        let rows = match self.known.get(&asked) {
            Some(rows) => *rows,
            None => {
                let mut rows = 0;
                for run in self.aged(age).clone().iter() {
                    rows += self.rows_of(&run.keys, range).await?;
                }
                self.known.insert(asked, rows);
                rows
            }
        };
        Ok((rows > 0).then_some(rows))
    }
    /// The estimate counts whole blocks, also for a range between two rows of one.
    async fn rows_of(&mut self, keys: &Keys, range: KeyRange) -> io::Result<u64> {
        let estimate = keys.estimate(range);
        if estimate == 0 {
            return Ok(0);
        }
        let mut rows = self.cursors.take(keys);
        rows.restart(range);
        let is_empty = rows.fill().await?.is_none();
        self.cursors.give(keys.clone(), rows);
        Ok(if is_empty { 0 } else { estimate })
    }
}
