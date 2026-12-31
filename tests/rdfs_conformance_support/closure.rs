//! One procedure for all questions: add what follows in RDFS, and look for the goal.
use super::{
    Asking,
    conformance_support::{Document, identity},
    procedures,
};
use rdfs_conformance::conformance_core::{
    index::MediaType,
    judge::Answer,
    product::{FactSink, Product, ProductIdentity, Question, Reply},
};

pub struct Closure;
impl Product for Closure {
    fn identity(&self) -> Option<ProductIdentity> {
        Some(identity())
    }
    fn reads(&self, media_type: &MediaType) -> bool {
        Document::is_readable(media_type)
    }
    async fn answer(&self, question: &Question, _: &mut FactSink) -> Reply {
        let answer = async {
            let asking = Asking::read(question).await?;
            let (has_goal, target) = (asking.goal.is_some(), asking.target());
            let holds = procedures::closure_holds(asking.premise, target, asking.selected).await;
            // That something isn't found is no proof that it doesn't follow.
            Ok(match (holds.map_err(Asking::error)?, has_goal) {
                (true, true) => Answer::Proved,
                (false, true) => Answer::NotDerived,
                (true, false) => Answer::Inconsistent,
                (false, false) => Answer::NoneFound,
            })
        };
        answer.await.unwrap_or_else(|answer: Answer| answer).into()
    }
}
