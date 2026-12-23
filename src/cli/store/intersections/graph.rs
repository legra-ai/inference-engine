//! Applies `cls-int1` to a graph for the lists of a round.
use super::{
    super::{
        graph::{AsView, Graph},
        key::KeyRange,
        run::{KeySession, Run},
        tasks::Tasks,
    },
    plan::Plan,
    worker::Worker,
};
use crate::{
    cli::id::Id,
    reasoning::{KeptList, ListRound},
};
use rdf_reasoning::OwlListRuleId;
use sort_governor::ColumnSession;
use std::{io, sync::Arc};

/// The result for the lists of a round.
#[derive(Default)]
pub(in crate::cli) struct Intersected {
    /// New rows.
    pub novel: u64,
    /// Rows and candidates that were looked at.
    pub matches: u64,
    /// The places of lists that this is not for.
    // bounded: one per list that is kept.
    pub left: Vec<usize>,
}
impl Graph {
    /// Add the members of the intersections among the lists of a round.
    ///
    /// Other lists are left, and so are those for a class of which the caller has to see
    /// new members with their premises.
    pub async fn intersect<P: AsView>(
        &mut self,
        round: &ListRound<'_, P>,
    ) -> io::Result<Intersected> {
        let mut result = Intersected::default();
        // bounded: one per list that is kept.
        let mut lists: Vec<KeptList<'_, Id>> = Vec::new();
        for (place, list) in round.lists.lists().enumerate() {
            let review = round.review.as_ref();
            let is_reviewed = review.is_some_and(|review| review.has_class(list.axiom[0]));
            if list.clause == OwlListRuleId::ClsInt1 && !is_reviewed {
                lists.push(list);
            } else {
                result.left.push(place);
            }
        }
        let view = round.view.as_view();
        let added = round.earlier.map(|earlier| view.added(earlier.as_view()));
        let typed = KeyRange::prefix(&[round.rdf_type.number()]);
        let may_match = |run: &Arc<Run>| run.keys.estimate(typed) > 0;
        if lists.is_empty() || !added.as_ref().is_none_or(|runs| runs.iter().any(may_match)) {
            return Ok(result);
        }
        let env = self.env().clone();
        let (plan, drives) = Plan::new(round, &lists, view.runs(), added).await?;
        drop(lists);
        let plan = Arc::new(plan);
        let session = ColumnSession::with_storage(env.budget.plan(), env.clone());
        let mut derived: KeySession = self.relation.others(session.distinct());
        let most = env.budget.sorted_rows().min(Worker::CANDIDATES);
        for drives in drives.map(Arc::new) {
            let empty = derived.fork();
            let batches = drives.batches(&plan.classes);
            let mut tasks = Tasks::new(env.budget.workers(), batches, |parts| {
                Worker::new(plan.clone(), drives.clone(), empty.fork(), most).run(parts)
            });
            while let Some((part, matches)) = tasks.next().await? {
                derived.join(part).await?;
                result.matches += matches;
            }
        }
        let derived = derived.with_workers(env.budget.workers());
        result.novel = self.infer(derived.finish().await?).await?;
        Ok(result)
    }
}
