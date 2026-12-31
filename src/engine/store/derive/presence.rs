//! The runs of a round, and which of them have rows for a premise.
use super::{
    super::{
        key::{Key, KeyRange, Order},
        relation::View,
        run::{Keys, Run},
    },
    lookup::Cursors,
};
use crate::reasoning::program::Relation;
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
/// Which rows of a view a premise reads.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Kind {
    Fact,
    Structure,
    Input,
}
impl Kind {
    const fn of(relation: Relation) -> Self {
        match relation {
            Relation::TripleTerm => Self::Structure,
            Relation::Input => Self::Input,
            _ => Self::Fact,
        }
    }
}
/// The runs of one relation, by when they were added.
struct Aged {
    current: Sources,
    /// The runs that every rule has read before, if there are any.
    old: Option<Sources>,
    added: Sources,
}
impl Aged {
    fn new(view: &View, earlier: Option<&View>) -> Self {
        Self {
            current: view.runs().into(),
            old: earlier.map(|earlier| view.before(earlier).into()),
            added: earlier
                .map_or_else(|| view.runs(), |earlier| view.added(earlier))
                .into(),
        }
    }
    /// Rows that a view has beside its facts. An earlier view can lack them, and then all are
    /// new.
    fn beside(view: &View, earlier: Option<&View>, rows: impl Fn(&View) -> Option<&View>) -> Self {
        let none = || Sources::from([]);
        let Some(current) = rows(view) else {
            return Self {
                current: none(),
                old: earlier.map(|_| none()),
                added: none(),
            };
        };
        let read = earlier.and_then(rows);
        Self {
            old: earlier.map(|_| read.map_or_else(none, |read| current.before(read).into())),
            ..Self::new(current, read)
        }
    }
    fn of(&self, age: Age) -> &Sources {
        match (age, &self.old) {
            (Age::Added, _) => &self.added,
            (Age::Old, Some(old)) => old,
            (Age::Old | Age::All, _) => &self.current,
        }
    }
}
/// The runs of a round.
pub(super) struct Runs {
    triples: Aged,
    structures: Aged,
    /// The facts of the input alone.
    input: Aged,
    /// The rows of the relations of the program, as they are now.
    // bounded: the runs of a relation.
    own: Vec<Keys>,
    /// About how many rows of these ages are in a range: zero only if there is none.
    // bounded: three for each premise of the finite rules.
    known: HashMap<(Kind, Age, [u128; 2]), u64>,
    cursors: Cursors,
}
impl Runs {
    pub fn new(view: &View, earlier: Option<&View>, own: Vec<Keys>) -> Self {
        Self {
            triples: Aged::new(view, earlier),
            structures: Aged::beside(view, earlier, View::structures),
            input: Aged::beside(view, earlier, View::input),
            own,
            known: HashMap::new(),
            cursors: Cursors::default(),
        }
    }
    /// Whether every rule has read some rows before.
    pub const fn has_old(&self) -> bool {
        self.triples.old.is_some()
    }
    /// What a premise reads in the join for the added rows of another one: the ones
    /// before that read the earlier rows, and the ones after it all, so that no
    /// combination is found twice.
    const fn age(&self, premise: usize, added: usize) -> Age {
        if !self.has_old() || premise > added {
            Age::All
        } else if premise == added {
            Age::Added
        } else {
            Age::Old
        }
    }
    const fn relation(&self, relation: Relation) -> &Aged {
        match Kind::of(relation) {
            Kind::Structure => &self.structures,
            Kind::Input => &self.input,
            Kind::Fact => &self.triples,
        }
    }
    pub fn of(&self, relation: Relation, premise: usize, added: usize) -> &Sources {
        self.relation(relation).of(self.age(premise, added))
    }
    /// Every row that says that a negated premise is false.
    pub fn excluding(&self, relation: Relation) -> Vec<Keys> {
        match relation {
            Relation::Own(_) => self.own.clone(),
            relation => {
                let runs = self.relation(relation).current.iter();
                runs.map(|run| run.keys.clone()).collect()
            }
        }
    }
    /// About how many rows of a range a premise reads, and `None` if there is none.
    /// A rule with such a premise has no match in this round, whatever its other
    /// premises have. This is asked again in each round.
    pub async fn rows(
        &mut self,
        relation: Relation,
        (premise, added): (usize, usize),
        range: KeyRange,
    ) -> io::Result<Option<u64>> {
        let age = self.age(premise, added);
        let asked = (
            Kind::of(relation),
            age,
            [range.first.number(), range.last.number()],
        );
        let rows = match self.known.get(&asked) {
            Some(rows) => *rows,
            None => {
                let mut rows = 0;
                for run in self.relation(relation).of(age).clone().iter() {
                    rows += self.rows_of(&run.keys, range).await?;
                }
                self.known.insert(asked, rows);
                rows
            }
        };
        Ok((rows > 0).then_some(rows))
    }
    /// About how many rows of a range have the same object, by the first rows of each run. The
    /// range has one predicate.
    pub async fn alike(
        &mut self,
        relation: Relation,
        (premise, added): (usize, usize),
        range: KeyRange,
    ) -> io::Result<u64> {
        let mut alike = 0;
        for run in self.of(relation, premise, added).clone().iter() {
            let mut rows = self.cursors.take(&run.keys);
            rows.restart(range);
            if let Some(keys) = rows.fill().await? {
                let object = |key: &Key| key.triple(Order::Pos)[2];
                let values = keys.chunk_by(|a, b| object(a) == object(b)).count();
                alike += keys.len().div_ceil(values) as u64;
            }
            self.cursors.give(run.keys.clone(), rows);
        }
        Ok(alike)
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
