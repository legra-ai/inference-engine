//! Which severities make that data does not conform.
use inference_engine::shacl::DisallowedSeverities;
use shacl_conformance::{
    Part,
    conformance_core::{
        index::IriText,
        judge::{Answer, ProductErrorKind},
        product::Question,
    },
};
use shacl_structural_model::Severity;

/// If the question has none, the standard says it: each one in 1.0, and the default of the engine
/// in 1.2.
pub fn disallowed(
    question: &Question,
    severities: Option<&[IriText]>,
) -> Result<DisallowedSeverities, Answer> {
    let Some(severities) = severities else {
        let mut older = [Part::Core10, Part::Sparql10, Part::AdvancedFeatures10].into_iter();
        let is_older = older.any(|part| question.profile == part.profile().into());
        return Ok(match is_older {
            true => DisallowedSeverities::every(),
            false => DisallowedSeverities::default(),
        });
    };
    let severities = severities
        .iter()
        .map(|iri| Severity::from_iri(iri.as_str()));
    let severities = severities.collect::<Result<_, _>>();
    severities.map_err(|error| Answer::error(ProductErrorKind::Internal, error.to_string()))
}
