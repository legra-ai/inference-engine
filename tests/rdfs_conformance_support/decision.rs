//! The procedures that can say yes and no, each for the questions that it is made for.
use super::{
    Asking,
    conformance_support::{Document, identity},
    procedures::{self, Decision},
};
use rdfs_conformance::{
    Regime,
    conformance_core::{
        index::MediaType,
        judge::Answer,
        product::{FactSink, Product, ProductIdentity, Question, Reply},
    },
};

/// If two procedures are made for a question, both are asked, and they must agree.
#[derive(Clone, Copy)]
pub enum Decisions {
    /// Both must have an answer.
    BothAnswer,
    /// One of them may have no answer. The answer of the other one counts then.
    OneAnswers,
}
impl Product for Decisions {
    fn identity(&self) -> Option<ProductIdentity> {
        Some(identity())
    }
    fn reads(&self, media_type: &MediaType) -> bool {
        Document::is_readable(media_type)
    }
    async fn answer(&self, question: &Question, _: &mut FactSink) -> Reply {
        let answer = async { self.decide(&Asking::read(question).await?).await };
        answer.await.unwrap_or_else(|answer| answer).into()
    }
}
impl Decisions {
    async fn decide(self, asking: &Asking) -> Result<Answer, Answer> {
        let has_goal = asking.goal.is_some();
        let decision = self.ask(asking).await.map_err(Asking::error)?;
        Ok(match decision {
            Decision::Proved(true) if has_goal => Answer::Proved,
            Decision::Proved(false) if has_goal => Answer::Refuted,
            Decision::Proved(_) => Answer::Consistent,
            Decision::Inconsistent if !has_goal => Answer::Inconsistent,
            // Anything follows then. No test with a goal is about that, so it would be a mistake.
            Decision::Inconsistent => {
                return Err(Asking::error("the premise has a contradiction".to_owned()));
            }
            Decision::Unsupported => Answer::Unsupported("there is no decision".to_owned()),
        })
    }
    async fn ask(self, asking: &Asking) -> Result<Decision, String> {
        let (premise, selected) = (asking.premise.clone(), asking.selected);
        match (asking.regime, &asking.goal) {
            (Regime::Simple, Some(goal)) if selected.is_empty() => {
                let decided = procedures::simple_decide(premise, goal.clone()).await;
                decided.map(Decision::Proved)
            }
            // It only finds proofs.
            (Regime::Datatypes, Some(goal)) => {
                let proof = procedures::simple_numeric_prove(premise, goal.clone(), selected);
                let proof = proof.await?;
                Ok(proof.map_or(Decision::Unsupported, Decision::Proved))
            }
            (Regime::Simple | Regime::Datatypes, _) => Ok(Decision::Unsupported),
            (Regime::Rdf, goal) => {
                let one = procedures::rdf_decide(premise.clone(), asking.target(), selected);
                let one = one.await?;
                // Without more datatypes, the other one often has no answer.
                if goal.is_some() && !selected.is_empty() {
                    let target = asking.target();
                    let other = procedures::numeric_decide(premise, target, selected, false);
                    return self.agree(one, other.await?);
                }
                Ok(one)
            }
            (Regime::Rdfs, goal) if selected.is_empty() => {
                let decision = procedures::decide(premise.clone(), asking.target()).await?;
                if let (Some(goal), Decision::Proved(true)) = (goal, &decision) {
                    let proof = procedures::check(premise, goal.clone()).await?;
                    let proof = proof.map_or(Decision::Unsupported, Decision::Proved);
                    return self.agree(decision, proof);
                }
                Ok(decision)
            }
            (Regime::Rdfs, _) => {
                procedures::numeric_decide(premise, asking.target(), selected, true).await
            }
        }
    }
    fn agree(self, one: Decision, other: Decision) -> Result<Decision, String> {
        match (self, one, other) {
            (_, one, other) if one == other => Ok(one),
            (Self::OneAnswers, Decision::Unsupported, known)
            | (Self::OneAnswers, known, Decision::Unsupported) => Ok(known),
            (_, one, other) => Err(format!(
                "one procedure says {one:?}, and another one {other:?}"
            )),
        }
    }
}
