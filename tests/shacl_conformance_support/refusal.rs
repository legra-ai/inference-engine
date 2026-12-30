//! Why the engine does not use shapes or rules.
use inference_engine::{
    engine::ShapesRefusal,
    shacl::ShapeProblem,
    sparql_rl::{CheckError, ConstructError},
    xpath_pattern::PatternError,
};
use shacl_conformance::conformance_core::judge::{Answer, ProductErrorKind};

/// SHACL says that a product fails if shapes cannot be used. That this version does not have
/// something yet is no such failure, and a limit is neither.
pub struct Refusal<'a>(pub &'a ShapesRefusal);
impl Refusal<'_> {
    pub fn answer(&self) -> Answer {
        let why = self.0.to_string();
        match self.0 {
            ShapesRefusal::Shape(error) => Self::of_problem(error.problem(), why),
            ShapesRefusal::TooLarge(_) => Answer::error(ProductErrorKind::Limit, why),
            ShapesRefusal::Literal(_) => Answer::Failure(why),
            // The runs here have no rules of OWL, and none of the caller.
            _ => Answer::Unsupported(why),
        }
    }
    fn of_problem(problem: &ShapeProblem, why: String) -> Answer {
        use ShapeProblem as P;
        match problem {
            P::Unsupported
            | P::UnsupportedCase(_)
            | P::ReadsCalculated(_)
            | P::UnsupportedQuery(_)
            | P::ProcessorOfSome
            // On purpose, as its running time has no bound (ADR 0025).
            | P::Pattern(PatternError::BackReference) => Answer::Unsupported(why),
            P::Query(error) => match **error {
                ConstructError::Unsupported { .. } | ConstructError::CanBeUnbound { .. } => {
                    Answer::Unsupported(why)
                }
                ConstructError::TooManyCases { .. } => Answer::error(ProductErrorKind::Limit, why),
                _ => Answer::Failure(why),
            },
            P::RuleSet(error) => match **error {
                CheckError::Import(_) => Answer::Unsupported(why),
                CheckError::TooManyComparisons { .. } => {
                    Answer::error(ProductErrorKind::Limit, why)
                }
                _ => Answer::Failure(why),
            },
            P::TooLarge | P::TooManyRules(_) => Answer::error(ProductErrorKind::Limit, why),
            _ => Answer::Failure(why),
        }
    }
}
