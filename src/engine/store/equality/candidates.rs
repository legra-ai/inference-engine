//! Pairs of terms that the facts of a graph make equal.
use super::{
    super::{
        Env, Handle,
        key::{Key, KeyRange, Order},
        run::{Copied, KeyCursor, Run},
        tasks::Tasks,
    },
    EdgeRow, Edges, Pairs,
    keys::Keys,
    single::Singles,
    values::SAME_VALUE,
};
use crate::{engine::id::Id, reasoning::EqualityVocabulary};
use sort_governor::ColumnSession;
use std::{io, sync::Arc};

pub(super) type EdgeSession = ColumnSession<EdgeRow, 5, Env>;

/// Finds equal terms in the facts that were added.
pub(super) struct Candidates {
    pub handle: Handle,
    pub vocabulary: EqualityVocabulary<Id>,
    /// Literals with one value: each with the first of them.
    pub values: Pairs,
    pub all: Vec<Arc<Run>>,
    pub added: Vec<Arc<Run>>,
}
/// A property of which a term has at most one value.
#[derive(Clone, Copy)]
struct Unique {
    property: u64,
    /// `Pso` if a subject has one object, and `Pos` if an object has one subject.
    order: Order,
}
impl Candidates {
    /// Terms of declarations that are read together.
    const PROPERTIES: usize = 1024;

    pub fn env(&self) -> &Arc<Env> {
        &self.handle.0.env
    }
    /// A pair for each fact `owl:sameAs`, and for each further value of a functional or
    /// inverse functional property one with the smallest value. The same for the values
    /// that a restriction allows one of, for members with the same key, and for literals with
    /// one value. So there are at most as many pairs as facts and literals, and those that
    /// matter have something new.
    ///
    /// The answer is `true` if a property gave one of them.
    pub async fn find(self: &Arc<Self>) -> io::Result<(Edges, bool)> {
        let sort = ColumnSession::with_storage(self.env().budget.plan(), self.env().clone());
        let mut edges: EdgeSession = sort.distinct();
        self.stated(&mut edges).await?;
        self.valued(&mut edges).await?;
        let kinds = [
            (self.vocabulary.functional, Order::Pso),
            (self.vocabulary.inverse_functional, Order::Pos),
        ];
        let mut caused = false;
        for (class, order) in kinds {
            caused |= self.values_of(class, order, &mut edges).await?;
        }
        caused |= Singles::new(self).find(&mut edges).await?;
        caused |= Keys::new(self).find(&mut edges).await?;
        let edges = edges.with_workers(self.env().budget.workers());
        Ok((edges.finish().await?, caused))
    }
    async fn stated(&self, edges: &mut EdgeSession) -> io::Result<()> {
        let same_as = KeyRange::prefix(&[self.vocabulary.same_as.number()]);
        for run in &self.added {
            let mut rows = run.keys.range(same_as);
            while let Some(rows) = rows.next().await? {
                let facts = rows.iter().map(|key| key.fields());
                let facts = facts.filter(|[_, o, s]| o != s);
                // bounded: one block of rows.
                let new: Vec<_> = facts
                    .map(|[p, o, s]| [o.min(s), o.max(s), p, o, s])
                    .collect();
                edges.extend(&new).await?;
            }
        }
        Ok(())
    }
    async fn valued(&self, edges: &mut EdgeSession) -> io::Result<()> {
        let mut rows = self.values.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let new: Vec<_> = rows
                .iter()
                .map(|[first, other]| [*first, *other, SAME_VALUE, *other, *first])
                .collect();
            edges.extend(&new).await?;
        }
        Ok(())
    }
    /// The pairs of every property of a class, and whether there is one.
    async fn values_of(
        self: &Arc<Self>,
        class: Id,
        order: Order,
        edges: &mut EdgeSession,
    ) -> io::Result<bool> {
        let mut caused = false;
        let range = KeyRange::prefix(&[self.vocabulary.rdf_type.number(), class.number()]);
        for run in &self.all {
            // Its facts have never been looked at, however old they are.
            let new = self.added.iter().any(|added| Arc::ptr_eq(added, run));
            let mut rows = run.keys.range(range);
            while let Some(found) = rows.fill().await? {
                let count = found.len().min(Self::PROPERTIES);
                // bounded: PROPERTIES terms.
                let found: Vec<u64> = found[..count].iter().map(|key| key.fields()[2]).collect();
                rows.consume(count);
                let empty = edges.fork().with_workers(1);
                let search = |property| {
                    let unique = Unique { property, order };
                    self.clone().search(unique, new, empty.fork())
                };
                let workers = self.env().budget.workers();
                let mut tasks = Tasks::new(workers, found.into_iter(), search);
                while let Some((part, found)) = tasks.next().await? {
                    caused |= found;
                    edges.join(part).await?;
                }
            }
        }
        Ok(caused)
    }
    async fn search(
        self: Arc<Self>,
        unique: Unique,
        new: bool,
        mut edges: EdgeSession,
    ) -> io::Result<(EdgeSession, bool)> {
        let mut caused = false;
        let range = KeyRange::prefix(&[unique.property]);
        let drivers = if new { &self.all } else { &self.added };
        if drivers.iter().any(|run| run.keys.estimate(range) > 0) {
            let mut groups = Groups::open(&self, unique).await?;
            for driver in drivers {
                caused |= groups.drive(self.env(), driver, &mut edges).await?;
            }
        }
        edges.flush().await?;
        Ok((edges, caused))
    }
}
/// The values that a property has for each term, over all runs of a graph.
struct Groups {
    unique: Unique,
    // bounded: one per run.
    values: Vec<KeyCursor>,
    range: KeyRange,
}
impl Groups {
    async fn open(candidates: &Candidates, unique: Unique) -> io::Result<Self> {
        let range = KeyRange::prefix(&[unique.property]);
        let mut values = Vec::with_capacity(candidates.all.len());
        for run in &candidates.all {
            let keys = run.ordered(candidates.env(), unique.copied()).await?;
            values.push(keys.range(range));
        }
        Ok(Self {
            unique,
            values,
            range,
        })
    }
    /// Look at every term that has a value in one of the runs, and answer whether one has
    /// several.
    async fn drive(
        &mut self,
        env: &Arc<Env>,
        driver: &Arc<Run>,
        edges: &mut EdgeSession,
    ) -> io::Result<bool> {
        let mut caused = false;
        for values in &mut self.values {
            values.restart(self.range);
        }
        let keys = driver.ordered(env, self.unique.copied()).await?;
        let mut terms = keys.range(self.range);
        let mut last = None;
        while let Some(rows) = terms.next().await? {
            for key in rows {
                let term = key.fields()[1];
                if last.replace(term) != Some(term) {
                    caused |= self.compare(term, edges).await?;
                }
            }
        }
        Ok(caused)
    }
    /// Pair every value of a term with the smallest one, and answer whether there are
    /// others.
    async fn compare(&mut self, term: u64, edges: &mut EdgeSession) -> io::Result<bool> {
        let mut caused = false;
        let start = Key::pack([self.unique.property, term, 0]);
        let mut least = u64::MAX;
        for values in &mut self.values {
            if let Some(rows) = values.seek(&start).await? {
                let [_, other, value] = rows[0].fields();
                if other == term {
                    least = least.min(value);
                }
            }
        }
        // bounded: one block of rows.
        let mut found = Vec::new();
        for values in &mut self.values {
            while let Some(rows) = values.fill().await? {
                let count = rows.partition_point(|key| key.fields()[1] == term);
                let others = rows[..count].iter().map(|key| key.fields()[2]);
                let others = others.filter(|value| *value != least);
                found.extend(others.map(|value| self.unique.edge(term, least, value)));
                let ended = count < rows.len();
                values.consume(count);
                if !found.is_empty() {
                    caused = true;
                    edges.extend(&found).await?;
                    found.clear();
                }
                if ended {
                    break;
                }
            }
        }
        Ok(caused)
    }
}
impl Unique {
    fn copied(self) -> Copied {
        Copied {
            order: self.order,
            // The order of the runs themselves needs no copy.
            predicate: (self.order != Order::Pos).then_some(self.property),
        }
    }
    /// The pair of two values, with the fact that has the second one.
    fn edge(self, term: u64, least: u64, value: u64) -> EdgeRow {
        let fact = Key::pack([self.property, term, value]).triple(self.order);
        let [s, p, o] = fact.map(Id::number);
        [least, value, p, o, s]
    }
}
