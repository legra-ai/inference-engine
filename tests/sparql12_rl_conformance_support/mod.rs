//! The engine with rules in SPARQL 1.2 RL, as the runner of the suites asks it.
#[path = "../conformance_support/mod.rs"]
pub mod conformance_support;
mod rules;
use conformance_support::{Document, Sender};
use inference_engine::engine::{Collected, Engine, FindingKind, RunEnd, Statements};
use rules::Rules;
use sparql_conformance::conformance_core::{
    index::MediaType,
    judge::{Answer, ProductErrorKind},
    product::{Asked, FactSink, Input, Product, ProductIdentity, Question, Reply},
};
use std::num::NonZeroUsize;

/// SPARQL 1.2 RL through the library.
pub struct SparqlRl;
impl SparqlRl {
    /// Sends what the rules infer from the data.
    async fn derive(data: &Input, rules: &Input, facts: &mut FactSink) -> Result<Reply, Answer> {
        let engine = Engine::new()
            .rule_sets([])
            .rules(Rules::read(rules).await?.executable()?)
            // The runner asks several questions at the same time.
            .workers(NonZeroUsize::MIN)
            .memory(64 << 20);
        let data = Statements::new(Document::statements(data, 0).await?);
        let mut results = Collected::default();
        match engine.run(data, &mut results).await {
            Ok(RunEnd::Complete(_)) => {}
            Ok(RunEnd::Limit(limit, _)) => {
                return Err(Answer::error(ProductErrorKind::Limit, limit.to_string()));
            }
            Err(error) => return Err(Answer::error(ProductErrorKind::Internal, error.to_string())),
        }
        let mut findings = results.findings.into_iter();
        if let Some(finding) = findings.find(|found| found.kind == FindingKind::OverturnedRule) {
            return Err(Answer::error(ProductErrorKind::Internal, finding.message));
        }
        let sent = Sender::new(facts).send(&results.facts).await;
        sent.map_err(|error| Answer::error(ProductErrorKind::Limit, error.to_string()))?;
        Ok(Reply::Facts {
            contradiction: false,
        })
    }
}
impl Product for SparqlRl {
    fn identity(&self) -> Option<ProductIdentity> {
        Some(conformance_support::identity())
    }
    fn reads(&self, media_type: &MediaType) -> bool {
        Rules::are_in(media_type) || Document::is_readable(media_type)
    }
    async fn answer(&self, question: &Question, facts: &mut FactSink) -> Reply {
        let answer = match &question.asked {
            Asked::Reading { document } => Rules::reading(document).await.map(Reply::from),
            Asked::Membership { documents, profile } => {
                let membership = Rules::membership(documents, profile).await;
                membership.map(Reply::from)
            }
            Asked::Derivation { data, rules } => Self::derive(data, rules, facts).await,
            _ => Err(Answer::Unsupported(
                "rules answer no such question".to_owned(),
            )),
        };
        answer.unwrap_or_else(Reply::from)
    }
}
