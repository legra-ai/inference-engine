//! The instances of the classes that shapes name, and the classes below them.
use super::{Hierarchy, Plan, joined::Joined, plan::Relation};
use crate::engine::{
    id::Id,
    store::{Env, key::Order, run::Run, tiers::Tiers},
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// The number of a set of classes, and a class or what belongs to it.
type Row = [u64; 2];
type Rows = ColumnRun<Row, 2, Env>;
type Session = ColumnSession<Row, 2, Env>;

/// What belongs to each set of classes: every instance of these and of all classes below them, or
/// these classes themselves.
pub(super) struct Instances(pub Rows);
impl Instances {
    /// `names` are `rdf:type` and `rdfs:subClassOf`.
    pub async fn find(
        env: &Arc<Env>,
        runs: &[Arc<Run>],
        hierarchy: &Hierarchy,
        plan: &Plan,
        names: [Id; 2],
    ) -> io::Result<Self> {
        let [rdf_type, below] = names.map(Id::number);
        let mut first: Session = env.sort_few();
        for (set, (_, classes)) in plan.classes.sets.iter().enumerate() {
            for class in classes {
                first.extend(&[[set as u64, class.number()]]).await?;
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
            let is_wanted = |set: u64| plan.classes.sets[set as usize].0 == Relation::Subclass;
            let mut rows = classes.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let wanted = rows.iter().filter(|[set, _]| is_wanted(*set)).copied();
                session.extend(&wanted.collect::<Vec<_>>()).await?;
            }
            let instances = plan.classes.sets.iter().enumerate();
            for (set, _) in instances.filter(|(_, (relation, _))| *relation == Relation::Instance) {
                let set = set as u64;
                let classes = classes.range([set, 0]..[set + 1, 0]);
                Sets::join(classes, &mut typed, &[], &mut session).await?;
            }
        }
        Ok(Self(session.finish().await?))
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
