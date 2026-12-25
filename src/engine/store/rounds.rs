//! Applies the rules of a round to a graph.
use super::{
    derive::{Derivation, Event, Reading, Reservations},
    graph::{AsView, Graph},
    relation::Relation,
};
use crate::{
    engine::id::Id,
    reasoning::{Inference, bulk::RuleRound},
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
        let reading = Reading {
            rules: round.rules,
            view: round.view.as_view(),
            earlier,
            known: runs(&self.relation),
            own: runs(&self.own),
            calculating: self.calculating(round.rules, round.view.as_view()).await?,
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
                if let Some(aside) = found.aside {
                    let env = self.env().clone();
                    self.own.push(&env, aside.own).await?;
                    self.used.push(&env, aside.used).await?;
                }
                Ok(Err([self.infer(found.keys).await?, found.matches]))
            }
        }
    }
}
