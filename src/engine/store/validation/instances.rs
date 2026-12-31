//! The instances of the classes that shapes name, and the classes below them.
use super::{Hierarchy, Plan, paths::Joined, plan::Relation};
use crate::engine::{
    id::Id,
    store::{Env, key::Order, run::Run, tiers::Tiers},
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{collections::BTreeSet, io, sync::Arc};

/// The number of a set of classes, and a class or what belongs to it.
type Row = [u64; 2];
type Rows = ColumnRun<Row, 2, Env>;
type Session = ColumnSession<Row, 2, Env>;

/// What belongs to each set of classes: every instance of these and of all classes below them, or
/// these classes themselves.
pub(super) struct Instances {
    rows: Rows,
    /// The numbers of the sets that somebody looked up.
    // bounded: by the statements of the shapes graph.
    sets: BTreeSet<u32>,
}
impl Instances {
    /// Look up what counts when these shapes decide, or all if there are none. `names` are `rdf:type` and `rdfs:subClassOf`.
    pub async fn find(
        env: &Arc<Env>,
        runs: &[Arc<Run>],
        hierarchy: &Hierarchy,
        plan: &Plan,
        names: [Id; 2],
        shapes: Option<&[usize]>,
    ) -> io::Result<Self> {
        let wanted = plan.sets_of(shapes);
        let [rdf_type, below] = names.map(Id::number);
        let mut first: Session = env.sort_few();
        #[cfg(test)]
        env.class_lookups
            .fetch_add(wanted.len(), std::sync::atomic::Ordering::Relaxed);
        for set in &wanted {
            for class in &plan.classes.sets[*set as usize].1 {
                first.extend(&[[u64::from(*set), class.number()]]).await?;
            }
        }
        let sets = Sets {
            env,
            below,
            stated: &plan.hierarchy,
        };
        let runs_with_classes = [runs, &hierarchy.0].concat();
        let first = first.finish().await?;
        let mut classes = sets.with_subclasses(&runs_with_classes, first).await?;
        let mut session: Session = env.sort();
        let mut typed = Joined::open(env, runs, Order::Pos, rdf_type).await?;
        if let Some(classes) = classes.single(env).await? {
            let has_classes = |set: u64| plan.classes.sets[set as usize].0 == Relation::Subclass;
            let mut rows = classes.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let rows = rows.iter().filter(|[set, _]| has_classes(*set)).copied();
                session.extend(&rows.collect::<Vec<_>>()).await?;
            }
            for set in wanted.iter().map(|set| u64::from(*set)) {
                if has_classes(set) {
                    continue;
                }
                let classes = classes.range([set, 0]..[set + 1, 0]);
                Sets::join(classes, &mut typed, &[], &mut session).await?;
            }
        }
        Ok(Self {
            rows: session.finish().await?,
            sets: wanted,
        })
    }
    /// What belongs to a set.
    pub fn of(&self, set: u32) -> io::Result<ColumnCursor<Row, 2, Env>> {
        self.expect(set)?;
        let set = u64::from(set);
        Ok(self.rows.range([set, 0]..[set + 1, 0]))
    }
    /// What belongs to all sets. Ask [`Self::expect`] about each one that is read.
    pub fn cursor(&self) -> ColumnCursor<Row, 2, Env> {
        self.rows.cursor()
    }
    /// Without its rows a set looks as if nothing belonged to it, and the result would be wrong.
    pub fn expect(&self, set: u32) -> io::Result<()> {
        if self.sets.contains(&set) {
            return Ok(());
        }
        Err(io::Error::other(
            "nobody looked for the instances of a class",
        ))
    }
}

/// Finds the classes below those of each set.
pub(in crate::engine::store) struct Sets<'a> {
    pub env: &'a Arc<Env>,
    /// `rdfs:subClassOf`.
    pub below: u64,
    /// More pairs of a class and one above it, in the order of the latter.
    pub stated: &'a [[Id; 2]],
}
impl Sets<'_> {
    /// The sets, with all classes below their own.
    pub async fn with_subclasses(
        &self,
        runs: &[Arc<Run>],
        first: Rows,
    ) -> io::Result<Tiers<Row, 2>> {
        let env = self.env;
        let mut latest = first;
        let mut known = Tiers::default();
        let mut subclasses = Joined::open(env, runs, Order::Pos, self.below).await?;
        while !latest.is_empty() {
            known.push(env, latest.clone()).await?;
            let mut next: Session = env.sort_few();
            for run in known.runs() {
                next = next.without(run.clone());
            }
            Self::join(latest.cursor(), &mut subclasses, self.stated, &mut next).await?;
            latest = next.finish().await?;
        }
        Ok(known)
    }
    /// For each class of each set, what the statements say about it. `stated` are more such
    /// pairs, by the class that comes second.
    async fn join(
        mut classes: ColumnCursor<Row, 2, Env>,
        joined: &mut Joined,
        stated: &[[Id; 2]],
        found: &mut Session,
    ) -> io::Result<()> {
        let mut last = None;
        // bounded: one block of rows, as is `waiting` with a few more.
        let mut subjects = Vec::new();
        let mut waiting: Vec<Row> = Vec::new();
        while let Some(rows) = classes.next().await? {
            for [set, class] in rows {
                // The classes start from the lowest again, as they do in each call.
                if last.replace(*set) != Some(*set) {
                    joined.restart();
                }
                joined.find(*class);
                while joined.next(&mut subjects).await? {
                    waiting.extend(subjects.iter().map(|subject| [*set, *subject]));
                    if waiting.len() >= super::Output::TOGETHER {
                        found.extend(&waiting).await?;
                        waiting.clear();
                    }
                }
                let from = stated.partition_point(|[_, above]| above.number() < *class);
                let same = stated[from..].iter();
                let same = same.take_while(|[_, above]| above.number() == *class);
                waiting.extend(same.map(|[below, _]| [*set, below.number()]));
            }
            found.extend(&waiting).await?;
            waiting.clear();
        }
        Ok(())
    }
}
