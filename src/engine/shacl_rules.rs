//! The rules of a shapes graph in a run (ADR 0026).
use super::{
    Program, RuleNames,
    datatypes::Mentions,
    store::{
        Handle, KnownSubclasses,
        validation::{Hierarchy, KnownConditions},
    },
    unvalued::Unvalued,
    validation::{ShapesFailure, ShapesRefusal},
};
use crate::{
    shacl::{InferenceRules, Purpose, ShapesGraph},
    sparql_rl::RuleLimits,
};
use std::io;

/// What a run asks of the rules of a shapes graph.
pub(crate) struct RulesWanted {
    pub purpose: Purpose,
    /// Finds literals that the run cannot take from a rule, if it interprets literals.
    pub unvalued: Option<Unvalued>,
    /// Whether the run has rules of SPARQL RL already.
    pub has_others: bool,
}
/// Rules of a shapes graph that a run can use.
pub(crate) struct ShaclRules {
    rules: InferenceRules,
    /// Statements of the input whose subclasses count in every graph.
    hierarchy: Hierarchy,
}
impl ShaclRules {
    /// The rules that the run has to apply. `None` if there are none.
    ///
    /// # Errors
    /// One of them cannot run, and then none does.
    pub fn read(
        graph: &ShapesGraph,
        hierarchy: Hierarchy,
        wanted: &RulesWanted,
    ) -> Result<Option<Self>, ShapesFailure> {
        let rules = InferenceRules::read(graph, wanted.purpose, &RuleLimits::standard())?;
        let Some(rules) = rules else {
            return Ok(None);
        };
        if wanted.has_others {
            return Err(ShapesFailure::Refused(ShapesRefusal::OtherRules));
        }
        if let Some(unvalued) = &wanted.unvalued
            && let Some((_, literal)) = unvalued.find(rules.program.whole())?
        {
            let refusal = ShapesRefusal::Literal(literal.to_string());
            return Err(ShapesFailure::Refused(refusal));
        }
        Ok(Some(Self { rules, hierarchy }))
    }
    /// How many rules of the shapes graph they are.
    pub const fn count(&self) -> usize {
        self.rules.rules
    }
    /// Make the store ready for the rules. Everything is loaded, and nothing was handed out.
    pub async fn start(self, storage: &Handle) -> io::Result<Program> {
        let whole = self.rules.program.whole();
        // bounded: by the statements of the shapes graph.
        let mut stated = Vec::with_capacity(self.rules.hierarchy.len());
        for [class, above] in &self.rules.hierarchy {
            let class = storage.resolve_iri(class.as_str()).await?;
            stated.push([class, storage.resolve_iri(above.as_str()).await?]);
        }
        storage.know_subclasses(KnownSubclasses {
            hierarchy: self.hierarchy,
            stated,
        })?;
        if let Some(conditions) = self.rules.conditions {
            storage.know_conditions(KnownConditions::new(storage, conditions).await?)?;
        }
        storage.name_terms(whole).await?;
        Ok(Program {
            mentions: Mentions::of_program(whole)?,
            rules: self.rules.program,
            names: RuleNames::new(self.rules.names),
        })
    }
}
/// What a run did with the rules of a shapes graph.
pub(crate) enum RulesOutcome {
    /// There are none, or nothing asked for them.
    None,
    /// Those of the input cannot be used, and the run went on without them.
    Refused(ShapesRefusal),
    /// So many were applied.
    Applied(usize),
}
