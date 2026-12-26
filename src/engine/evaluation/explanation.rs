//! Says which node expression has ended a run.
use super::{Evaluation, EvaluationError};
use crate::{engine::contradictions::Words, shacl::ShapeError};

impl Evaluation {
    /// The same error, or that of the node expression behind it.
    pub(super) async fn explained(
        &self,
        error: EvaluationError,
    ) -> Result<EvaluationError, EvaluationError> {
        let Some(failed) = self.storage.take_failed() else {
            return Ok(error);
        };
        let Some(check) = self.checks.get(failed.check) else {
            return Ok(error);
        };
        let words = Words(self.storage.clone());
        let focus = match failed.focus {
            Some(focus) => Some(self.storage.text(focus).await?),
            None => None,
        };
        Ok(EvaluationError::Expression {
            error: ShapeError::of_check(check),
            focus,
            graph: words.graph(failed.graph).await?,
        })
    }
}
