//! What the engine does with the documents of a question.
use super::{documents::Documents, refusal::Refusal};
use inference_engine::engine::{
    Collected, Engine, EngineError, FindingDetails, FindingKind, RunEnd, Statements,
};
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use shacl_conformance::conformance_core::judge::{Answer, ProductErrorKind};
use std::num::NonZeroUsize;

#[derive(Clone, Copy)]
pub enum Task {
    /// The report.
    Validation,
    /// What the rules infer.
    Derivation,
}
impl Task {
    /// Only shapes and SHACL rules, without those of OWL.
    fn engine(self) -> Engine {
        let engine = Engine::new()
            .rule_sets([])
            // The runner asks several questions at the same time.
            .workers(NonZeroUsize::MIN)
            .memory(64 << 20);
        match self {
            Self::Validation => engine.findings_only().report_in(GraphName::Default),
            Self::Derivation => engine,
        }
    }
}

/// The facts of a run.
pub struct Found(Vec<Quad>);
impl Found {
    /// Run the rules. If they are in the data, also run them from there, which must give the same.
    pub async fn of(task: Task, documents: &Documents) -> Result<Self, Answer> {
        let engine = task.engine().shapes(documents.shapes()?);
        let found = Self::with(engine, documents).await;
        if documents.is_one() {
            let own = Self::with(task.engine(), documents).await;
            let [found, own] =
                [&found, &own].map(|found| found.as_ref().ok().map(Self::unlabelled));
            if found != own {
                let both = format!("{own:?} with the rules in the data, and {found:?} apart");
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
    /// The facts in an order, with blank nodes that all look the same.
    fn unlabelled(&self) -> Vec<String> {
        let term = |term: &Term| match term {
            Term::BlankNode(_) => "_:".to_owned(),
            term => format!("{term:?}"),
        };
        let facts = self.0.iter().map(|fact| {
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
