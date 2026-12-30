//! The engine with SHACL rules, as the runner of the suites asks it.
#[path = "../conformance_support/mod.rs"]
pub mod conformance_support;
mod documents;
mod found;
mod refusal;
use conformance_support::{Document, Sender};
use documents::Documents;
use found::{Found, Task};
use shacl_conformance::conformance_core::{
    index::MediaType,
    judge::{Answer, ProductErrorKind},
    product::{Asked, FactSink, Product, ProductIdentity, Question, Reply},
};

/// SHACL rules, and shapes for what they infer, through the library.
pub struct Shacl;
impl Product for Shacl {
    fn identity(&self) -> Option<ProductIdentity> {
        Some(conformance_support::identity())
    }
    fn reads(&self, media_type: &MediaType) -> bool {
        Document::is_readable(media_type)
    }
    async fn answer(&self, question: &Question, facts: &mut FactSink) -> Reply {
        let (task, reply, data, shapes) = match &question.asked {
            Asked::Validation {
                data,
                shapes,
                // The default of the engine is that of SHACL 1.2.
                disallowed_severities: None,
            } => (Task::Validation, Reply::Report, data, shapes),
            Asked::Derivation { data, rules } => {
                let reply = Reply::Facts {
                    contradiction: false,
                };
                (Task::Derivation, reply, data, rules)
            }
            _ => return Answer::Unsupported("rules answer no such question".to_owned()).into(),
        };
        let answered = async {
            let documents = Documents::read(question, data, shapes).await?;
            let found = Found::of(task, &documents).await?;
            // With the documents the runner can tell whether a blank node is the right one.
            let mut sender = Sender::new(facts);
            for statements in [&documents.named()?, found.facts()] {
                let sent = sender.send(statements).await;
                sent.map_err(|error| Answer::error(ProductErrorKind::Limit, error.to_string()))?;
            }
            Ok(reply)
        };
        answered
            .await
            .unwrap_or_else(|answer: Answer| answer.into())
    }
}
