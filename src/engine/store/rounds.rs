//! Applies the rules of a round to a graph.
use super::{
    derive::{Derivation, Event, Reading, Reservations},
    graph::{AsView, Graph},
    relation::Relation,
};
use crate::{
    engine::id::Id,
    reasoning::{Inference, bulk::RuleRound, program::Rule},
};
use std::io;

impl Graph {
    /// Start to apply rules to a view on every worker.
    pub async fn derive(&mut self, round: &RuleRound<'_, impl AsView>) -> io::Result<Derivation> {
        let reservations = Reservations {
            hidden: round.hidden.clone(),
            review: round.review.clone(),
            reports: round.reports,
        };
        let earlier = round.earlier.map(AsView::as_view);
        let runs = |relation: &Relation| relation.runs().map(|(_, keys)| keys).collect();
        // Groups are complete when their rule starts. Later facts do not extend them, but the
        // end of the run finds out whether they would.
        let may_run = |rule: &&Rule<Id>| earlier.is_none() || rule.grouping.is_none();
        let rules: Vec<_> = round.rules.iter().filter(may_run).cloned().collect();
        let reading = Reading {
            rules: &rules,
            view: round.view.as_view(),
            earlier,
            known: runs(&self.relation),
            own: runs(&self.own),
            calculating: self.calculating(&rules, round.view.as_view()).await?,
        };
        Derivation::start(self.env(), reading, reservations).await
    }
    /// The next tuple to review, or the number of new rows and of examined ones.
    pub async fn advance(
        &mut self,
        derivation: &mut Derivation,
    ) -> io::Result<Result<Inference<Id>, [u64; 2]>> {
        match derivation.next().await? {
            Event::Review(inference) => Ok(Ok(inference)),
            Event::Done(found) => {
                let mut grouped = None;
                if let Some(aside) = found.aside {
                    let env = self.env().clone();
                    grouped = Some(aside.grouped);
                    self.own.push(&env, aside.own).await?;
                    self.used.push(&env, aside.used).await?;
                }
                let groupings = std::mem::take(&mut derivation.groupings);
                if !groupings.is_empty() {
                    self.group(groupings, grouped.as_ref()).await?;
                }
                Ok(Err([self.infer(found.keys).await?, found.matches]))
            }
        }
    }
}
