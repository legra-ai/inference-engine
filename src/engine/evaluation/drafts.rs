//! Runs a program of which some facts are no result (ADR 0026).
use super::{Evaluation, EvaluationError, Plan, Program, Rules, Share};
use crate::{
    engine::{
        datatypes::Mentions,
        findings::Findings,
        store::{Concluded, Graph},
    },
    reasoning::{LayeredReasoner, Reasoner, RuleSelection},
};

/// The parts of such a program. Each runs on a draft of its own.
pub(super) struct Drafts {
    /// With the named rules, unless the closure has them.
    // bounded: the layers of one finite program, as the other one.
    parts: Vec<LayeredReasoner>,
    /// The program alone, for a validation.
    alone: Vec<LayeredReasoner>,
    /// How many parts there are.
    count: usize,
    /// The datatypes that the program mentions.
    mentions: Mentions,
}
impl Drafts {
    /// `None` if every fact is a result. `named` are the named rules that the graph needs.
    pub fn new(rules: &Rules, named: &RuleSelection) -> Option<Self> {
        let program: &Program = rules.program.as_ref()?;
        let parts = program.rules.drafts();
        if parts.is_empty() {
            return None;
        }
        let with = |selection: &RuleSelection| {
            let reasoner = Reasoner::for_rules(selection, rules.limits.of_rules());
            let parts = parts.iter();
            let parts = parts.map(|part| LayeredReasoner::new(&reasoner, part));
            parts.collect::<Vec<_>>()
        };
        Some(Self {
            count: parts.len(),
            mentions: program.mentions,
            parts: match rules.closure {
                true => Vec::new(),
                false => with(named),
            },
            alone: match rules.validates_program {
                true => with(&RuleSelection::default()),
                false => Vec::new(),
            },
        })
    }
}
impl Evaluation {
    /// Start a graph with what the program concludes for it, if a part of that is no result.
    /// Then only the named rules are left to run. Returns whether it was so.
    pub(super) async fn adopt(&mut self, graph: &mut Graph) -> Result<bool, EvaluationError> {
        let Some(drafts) = &self.drafts else {
            return Ok(false);
        };
        let (count, mentions) = (drafts.count, drafts.mentions);
        let mut concluded = Concluded::default();
        for part in 0..count {
            let mut draft = self.store(graph.draft(&concluded, true).await?);
            draft.graph.open_triple_terms().await?;
            // What is found in a draft is about the draft, but for wrong conclusions.
            self.storage.start_attempt().await?;
            let derived = match &mut self.plan {
                Plan::Closure(closures) => {
                    Box::pin(closures.derive(draft, Share::Part(part))).await?
                }
                Plan::Rules(_) => {
                    let reasoner = &self.drafts.as_ref().expect("there are drafts").parts[part];
                    let (storage, name) = (self.storage.clone(), graph.name);
                    let mut findings = Findings {
                        storage,
                        graph: name,
                    };
                    Box::pin(Self::apply_all(reasoner, &mut draft, &mut findings)).await?;
                    draft
                }
            };
            self.storage.end_attempt(false).await?;
            concluded = derived.graph.conclude(concluded, part + 1 == count).await?;
        }
        graph.adopt(concluded, self.strict.is_some()).await?;
        graph.mentions = graph.mentions.with(mentions);
        Ok(true)
    }
    /// The same for a copy that a validation looks at. No other rules run for it.
    pub(super) async fn adopt_alone(&self, copy: &mut Graph) -> Result<bool, EvaluationError> {
        let Some(drafts) = &self.drafts else {
            return Ok(false);
        };
        let mut concluded = Concluded::default();
        for (part, reasoner) in drafts.alone.iter().enumerate() {
            let mut draft = self.store(copy.draft(&concluded, false).await?);
            draft.graph.open_triple_terms().await?;
            let (storage, graph) = (self.storage.clone(), copy.name);
            let mut findings = Findings { storage, graph };
            Box::pin(Self::apply_all(reasoner, &mut draft, &mut findings)).await?;
            let is_last = part + 1 == drafts.count;
            concluded = draft.graph.conclude(concluded, is_last).await?;
        }
        copy.adopt(concluded, false).await?;
        Ok(true)
    }
}
