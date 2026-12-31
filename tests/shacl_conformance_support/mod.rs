//! The engine with shapes and SHACL rules, as the runner of the suites asks it.
#[path = "../conformance_support/mod.rs"]
pub mod conformance_support;
mod documents;
mod evaluation;
mod found;
mod refusal;
mod severities;
use conformance_support::{Document, Sender};
use documents::Documents;
use evaluation::Evaluation;
use found::{Found, Task};
use shacl_conformance::conformance_core::{
    index::MediaType,
    judge::{Answer, ProductErrorKind},
    product::{Asked, FactSink, Product, ProductIdentity, Question, Reply},
};

/// Shapes and SHACL rules, through the library.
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
                disallowed_severities: severities,
            } => match severities::disallowed(question, severities.as_deref()) {
                Ok(disallowed) => (Task::Validation(disallowed), Reply::Report, data, shapes),
                Err(answer) => return answer.into(),
            },
            Asked::Derivation { data, rules } => {
                let reply = Reply::Facts {
                    contradiction: false,
                };
                (Task::Derivation, reply, data, rules)
            }
            Asked::Evaluation {
                data,
                expression,
                focus,
                scope,
            } => {
                let answered = async {
                    let data = Document::statements(data, 0).await?;
                    let evaluation = Evaluation::new(data, expression, focus.as_ref(), scope)?;
                    let sent = Sender::new(facts).send(&evaluation.answer().await?).await;
                    sent.map_err(|error| {
                        Answer::error(ProductErrorKind::Limit, error.to_string())
                    })?;
                    Ok(Reply::Nodes)
                };
                return answered
                    .await
                    .unwrap_or_else(|answer: Answer| answer.into());
            }
            _ => return Answer::Unsupported("shapes answer no such question".to_owned()).into(),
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
