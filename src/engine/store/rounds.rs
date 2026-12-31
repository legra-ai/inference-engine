//! Applies the rules of a round to a graph.
use super::{
    derive::{Derivation, Event, Reading, Reservations},
    drafts::Draft,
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
            counts: true,
        };
        let earlier = round.earlier.map(AsView::as_view);
        let runs = |relation: &Relation| relation.runs().map(|(_, keys)| keys).collect();
        // Groups are complete when their rule starts. Later facts do not extend them, but the
        // end of the run finds out whether they would.
        let may_run = |rule: &&Rule<Id>| earlier.is_none() || rule.grouping.is_none();
        let mut rules: Vec<_> = round.rules.iter().filter(may_run).cloned().collect();
        // A rule can conclude an expected fact that it has read, and then this stays.
        rules
            .iter_mut()
            .for_each(|rule| rule.restates = self.keeps_all());
        let calculating = self.calculating(&rules, round.view.as_view()).await?;
        let named = self.handle.0.named.get();
        let asked = named.zip(self.written_to());
        let draft = self.draft.as_ref();
        let reading = Reading {
            rules: &rules,
            view: round.view.as_view(),
            earlier,
            known: runs(draft.and_then(Draft::known).unwrap_or(&self.relation)),
            own: runs(&self.own),
            beside: self.structures.as_ref().map_or_else(Vec::new, runs),
            calculating,
            asked,
        };
        Derivation::start(self.env(), reading, reservations).await
    }
    /// Whether rounds since the last call found new pairs of nodes that a path connects.
    pub const fn found_paths(&mut self) -> bool {
        std::mem::replace(&mut self.has_new_paths, false)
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
                    if let Some(paths) = aside.paths.filter(|paths| !paths.is_empty()) {
                        let structures = self.structures.get_or_insert_default();
                        structures.push(&env, paths).await?;
                        self.has_new_paths = true;
                    }
                }
                let groupings = std::mem::take(&mut derivation.groupings);
                if !groupings.is_empty() {
                    self.group(groupings, grouped.as_ref()).await?;
                }
                self.refuse_failures(&found.keys).await?;
                let mut keys = found.keys;
                if let Some(draft) = &mut self.draft {
                    let env = self.handle.0.env.clone();
                    keys = draft.take(&env, &self.relation, keys).await?;
                    draft.expect(&env, &keys).await?;
                }
                Ok(Err([self.infer(keys).await?, found.matches]))
            }
        }
    }
}
