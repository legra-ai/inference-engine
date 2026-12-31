//! What the engine does with the documents of a question.
use super::{documents::Documents, refusal::Refusal};
use inference_engine::engine::{
    Collected, Engine, EngineError, FindingDetails, FindingKind, RunEnd, Statements,
};
use inference_engine::shacl::DisallowedSeverities;
use rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term};
use shacl_conformance::conformance_core::judge::{Answer, ProductErrorKind};
use std::{collections::HashSet, num::NonZeroUsize};

const NOTE: &str = "https://ekgf.org/ontology/data-quality#Note";

#[derive(Clone)]
pub enum Task {
    /// The report. Results with these severities make that the data does not conform.
    Validation(DisallowedSeverities),
    /// What the rules infer.
    Derivation,
}
impl Task {
    /// Only shapes and SHACL rules, without those of OWL.
    pub fn engine(self) -> Engine {
        let engine = Engine::new()
            .rule_sets([])
            // The runner asks several questions at the same time.
            .workers(NonZeroUsize::MIN)
            .memory(64 << 20);
        match self {
            Self::Validation(disallowed) => engine
                .findings_only()
                .conformance_disallows(disallowed)
                .report_in(GraphName::Default),
            Self::Derivation => engine,
        }
    }
}

/// The facts of a run.
pub struct Found(Vec<Quad>);
impl Found {
    /// Use the shapes. If they are in the data, also use them from there, which must give the same.
    pub async fn of(task: Task, documents: &Documents) -> Result<Self, Answer> {
        let engine = task.clone().engine().shapes(documents.shapes()?);
        let found = Self::with(engine, documents).await;
        if documents.is_one() {
            let own = Self::with(task.engine(), documents).await;
            let [apart, own] =
                [&found, &own].map(|found| found.as_ref().ok().map(Self::unlabelled));
            if apart != own {
                let [apart, own] = [apart, own].map(Option::unwrap_or_default);
                let only = |these: &[String], others: &[String]| {
                    let only = these.iter().filter(|fact| !others.contains(fact));
                    only.cloned().collect::<Vec<_>>().join(", ")
                };
                let both = format!(
                    "{} facts with the shapes in the data, only there [{}]; {} apart, only there [{}]",
                    own.len(),
                    only(&own, &apart),
                    apart.len(),
                    only(&apart, &own)
                );
                return Err(Answer::error(ProductErrorKind::Internal, both));
            }
        }
        found
    }
    pub const fn facts(&self) -> &Vec<Quad> {
        &self.0
    }
    async fn with(engine: Engine, documents: &Documents) -> Result<Self, Answer> {
        let mut results = Collected::default();
        let statements = Statements::new(documents.data().to_vec());
        match engine.run(statements, &mut results).await {
            Ok(RunEnd::Complete(_)) => {}
            Ok(RunEnd::Limit(limit, _)) => {
                return Err(Answer::error(ProductErrorKind::Limit, limit.to_string()));
            }
            Err(EngineError::Shapes(refusal)) => return Err(Refusal(&refusal).answer()),
            Err(error) => return Err(Answer::error(ProductErrorKind::Internal, error.to_string())),
        }
        for finding in results.findings {
            match (finding.kind, &finding.details) {
                // Rules in the data that cannot be used do not end the run.
                (FindingKind::UnusedRules, FindingDetails::UnusedShapes(refusal)) => {
                    return Err(Refusal(refusal).answer());
                }
                // The facts are then those without the rules.
                (FindingKind::UnusedRules | FindingKind::OverturnedRule, _) => {
                    return Err(Answer::error(ProductErrorKind::Internal, finding.message));
                }
                _ => {}
            }
        }
        Ok(Self(results.facts))
    }
    /// The nodes with what the report notes about the documents, such as an import that is not
    /// loaded. That can depend on where the shapes are, and `shacl_reports.rs` tests it.
    // bounded: by the statements of a test case.
    fn notes(&self) -> HashSet<&BlankNodeId> {
        let notes = self.0.iter().filter_map(|fact| {
            let triple = fact.triple();
            match (triple.subject(), triple.object()) {
                (Subject::BlankNode(node), Term::Iri(class)) if class.as_str() == NOTE => {
                    Some(node)
                }
                _ => None,
            }
        });
        notes.collect()
    }
    /// The facts in an order, without notes, and with blank nodes that all look the same.
    fn unlabelled(&self) -> Vec<String> {
        let notes = self.notes();
        let is_about_note = |fact: &&Quad| {
            let triple = fact.triple();
            let subject =
                matches!(triple.subject(), Subject::BlankNode(node) if notes.contains(node));
            let object = matches!(triple.object(), Term::BlankNode(node) if notes.contains(node));
            subject || object
        };
        let term = |term: &Term| match term {
            Term::BlankNode(_) => "_:".to_owned(),
            Term::Iri(iri) => format!("<{iri}>"),
            term => format!("{term:?}"),
        };
        let facts = self.0.iter().filter(|fact| !is_about_note(fact));
        let facts = facts.map(|fact| {
            let triple = fact.triple();
            let subject = match triple.subject() {
                Subject::BlankNode(_) => "_:".to_owned(),
                subject => format!("{subject:?}"),
            };
            let object = term(triple.object());
            format!(
                "{subject} {} {object} {:?}",
                triple.predicate(),
                fact.graph()
            )
        });
        let mut facts: Vec<_> = facts.collect();
        facts.sort_unstable();
        facts
    }
}
