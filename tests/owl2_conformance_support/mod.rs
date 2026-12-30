//! The engine with OWL 2 RL, as the runner of the suites asks it.
#[path = "../conformance_support/mod.rs"]
mod conformance_support;
pub mod expected;
mod premise;
mod results;
use conformance_support::Document;
use inference_engine::engine::{Engine, EngineError, RunEnd, SameAs, Statements};
use owl2_conformance::conformance_core::{
    index::MediaType,
    judge::{Answer, ProductErrorKind},
    product::{Asked, FactSink, Product, ProductIdentity, Question, Reply},
};
use premise::Premise;
use results::Results;
use std::num::NonZeroUsize;

/// All rules of OWL 2 RL, through the library.
pub struct Owl2Rl;
impl Product for Owl2Rl {
    fn identity(&self) -> Option<ProductIdentity> {
        Some(conformance_support::identity())
    }
    fn reads(&self, media_type: &MediaType) -> bool {
        Document::is_readable(media_type)
    }
    async fn answer(&self, question: &Question, facts: &mut FactSink) -> Reply {
        let (Asked::Consistency { .. } | Asked::Entailment { .. }) = question.asked else {
            return Answer::Unsupported("rules answer no such question".to_owned()).into();
        };
        match Self::contradiction(question, facts).await {
            Ok(contradiction) => Reply::Facts { contradiction },
            Err(answer) => answer.into(),
        }
    }
}
impl Owl2Rl {
    /// Send the premise and all that follows from it, and say whether it has a contradiction.
    async fn contradiction(question: &Question, facts: &mut FactSink) -> Result<bool, Answer> {
        let premise = Premise::read(question).await?;
        let mut results = Results::new(facts);
        // The engine gives only what is new.
        let stated = results.send(premise.statements()).await;
        stated.map_err(|error| Answer::error(ProductErrorKind::Limit, error.to_string()))?;
        let engine = Engine::new()
            .same_as(SameAs::Expanded)
            .include_axioms()
            // The runner asks several questions at the same time.
            .workers(NonZeroUsize::MIN)
            .memory(64 << 20);
        let statements = Statements::new(premise.into_statements());
        match engine.run(statements, &mut results).await {
            Ok(RunEnd::Complete(_)) => Ok(results.has_contradiction()),
            Ok(RunEnd::Limit(limit, _)) => {
                Err(Answer::error(ProductErrorKind::Limit, limit.to_string()))
            }
            Err(EngineError::Sink(error)) => {
                Err(Answer::error(ProductErrorKind::Limit, error.to_string()))
            }
            Err(error) => Err(Answer::error(ProductErrorKind::Internal, error.to_string())),
        }
    }
}
