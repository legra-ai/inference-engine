//! The rules of a shapes graph in a run (ADR 0026).
use super::{
    Program, RuleNames,
    datatypes::Mentions,
    store::{
        Handle, KnownChecks, KnownQueries, KnownSubclasses,
        validation::{Hierarchy, KnownConditions},
    },
    unvalued::Unvalued,
    validation::{ShapesFailure, ShapesRefusal},
};
use crate::{
    shacl::{
        Conditions, DisallowedSeverities, Endless, InferenceRules, KnownCheck, Purpose,
        ShapesGraph, Unmade, vocabulary as v,
    },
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
    /// What makes a node not conform to a condition, or to a shape of the same graph.
    pub disallowed: DisallowedSeverities,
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
        let Some(mut rules) = rules else {
            return Ok(None);
        };
        rules.conditions = rules.conditions.map(|conditions| Conditions {
            shapes: conditions.shapes.disallowing(wanted.disallowed.clone()),
            ..conditions
        });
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
    /// Variables of their templates that never have a value.
    pub fn unmade(&self) -> &[Unmade] {
        &self.rules.unmade
    }
    /// Those that may go on for ever.
    pub fn endless(&self) -> &[Endless] {
        &self.rules.endless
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
        let queries = KnownQueries::new(&self.rules.queries)?;
        let mentions = Mentions::of_program(whole)?.with(queries.mentions);
        storage.know_queries(queries)?;
        storage.name_terms(whole).await?;
        let checks = self.rules.checks;
        if !checks.is_empty() {
            // bounded: the rules of the shapes graph.
            let mut subjects = Vec::with_capacity(checks.len());
            for number in 0..checks.len() {
                let subject = KnownCheck::subject(number);
                subjects.push(storage.resolve_iri(subject.as_str()).await?);
            }
            let predicate = storage.resolve_iri(KnownCheck::FAILS).await?;
            storage.know_checks(KnownChecks {
                predicate,
                subjects,
            })?;
        }
        let rules = match self.rules.if_temporary {
            Some(rules) if storage.has_iri(v::TEMPORARY).await? => rules,
            _ => self.rules.program,
        };
        Ok(Program {
            mentions,
            rules,
            checks: checks.into(),
            names: RuleNames::new(self.rules.names),
        })
    }
}
/// Rules of a shapes graph that a run applied, and what there is to say about them.
// bounded: written out in the shapes graph.
pub(crate) struct AppliedRules {
    /// How many they are.
    pub count: usize,
    /// What their templates name in vain.
    pub unmade: Vec<Unmade>,
    /// Those that may go on for ever.
    pub endless: Vec<Endless>,
}
impl From<&ShaclRules> for AppliedRules {
    fn from(rules: &ShaclRules) -> Self {
        Self {
            count: rules.count(),
            unmade: rules.unmade().to_vec(),
            endless: rules.endless().to_vec(),
        }
    }
}
/// What a run did with the rules of a shapes graph.
pub(crate) enum RulesOutcome {
    /// There are none, or nothing asked for them.
    None,
    /// Those of the input cannot be used, and the run went on without them.
    Refused(ShapesRefusal),
    /// Some were applied.
    Applied(AppliedRules),
}

#[cfg(test)]
mod tests;
