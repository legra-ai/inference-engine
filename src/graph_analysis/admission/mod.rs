//! Indexed graph-set and dataset-name admission; see ADR 0004.
mod provider;
mod run;
mod types;
pub use provider::{
    DatasetDeclarations, DatasetSetStore, GraphDeclarationCursor, GraphEntry, MemberMark,
};
pub use types::{AdmissionError, AdmissionLimits};
/// Bounded coordinator constructing one isolated set-valued dataset candidate.
pub struct DatasetAdmission {
    limits: AdmissionLimits,
}
impl DatasetAdmission {
    /// Configure charged work independently of dataset cardinality.
    pub const fn new(limits: AdmissionLimits) -> Self {
        Self { limits }
    }
    /// Admit complete explicit graph declarations without mutating asserted input.
    ///
    /// Repeated names require exact set equality. Failure aborts staging; caller
    /// owns currentness and atomic publication of a successful candidate.
    pub async fn admit<D: DatasetDeclarations, W: DatasetSetStore<D::Name, D::Term>>(
        &self,
        input: &D,
        store: &mut W,
    ) -> Result<W::Candidate, AdmissionError<D::Error, W::Error>> {
        if input.is_cancelled() {
            return Err(AdmissionError::Cancelled);
        }
        let Some(remaining) = self.limits.work().get().checked_sub(3) else {
            return Err(AdmissionError::WorkLimit);
        };
        store.begin().await.map_err(AdmissionError::Storage)?;
        let mut context = run::Context {
            input,
            store,
            remaining,
            used: 0,
            ordinal: 0,
            conflict: false,
        };
        let result = match context.run().await {
            Ok(()) => {
                if input.is_cancelled() {
                    Err(AdmissionError::Cancelled)
                } else {
                    match context.store.seal().await {
                        Ok(candidate) => {
                            if input.is_cancelled() {
                                Err(AdmissionError::Cancelled)
                            } else {
                                Ok(candidate)
                            }
                        }
                        Err(error) => Err(AdmissionError::Storage(error)),
                    }
                }
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(candidate) => Ok(candidate),
            Err(prior) => match context.store.abort().await {
                Ok(()) => Err(prior),
                Err(error) => Err(AdmissionError::Cleanup {
                    prior: Box::new(prior),
                    error,
                }),
            },
        }
    }
}
#[cfg(test)]
mod tests;
