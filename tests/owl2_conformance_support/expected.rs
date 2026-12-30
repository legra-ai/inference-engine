//! The number of answers of each sort.
//!
//! The runner accepts any answer to a check that has an erratum, and also "not supported". It
//! cannot know how many checks there should be either. So this looks at all of that.
use owl2_conformance::conformance_core::{
    index::CheckKind,
    judge::{ErratumAnswer, Failure, Grade},
    runner::SelectionResult,
};
use std::collections::HashMap;

/// Nine entailments are not found, as `known-failures.toml` says. Seven more do not follow,
/// although the W3C says so, and the engine must not find them.
const EXPECTED: [(CheckKind, Grade, usize); 6] = [
    (CheckKind::Consistent, Grade::PassedNothingFound, 54),
    (CheckKind::Inconsistent, Grade::Passed, 14),
    (CheckKind::Entails, Grade::Passed, 10),
    (CheckKind::Entails, Grade::Failed(Failure::NothingFound), 9),
    (
        CheckKind::Entails,
        Grade::Erratum(ErratumAnswer::AsCorrected),
        7,
    ),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 4),
];

/// What is not as expected. The numbers count only if all checks ran.
pub fn differences(results: &[SelectionResult]) -> Vec<String> {
    let mut differences = Vec::new();
    for result in results {
        let mut found = HashMap::<(CheckKind, Grade), usize>::new();
        for record in &result.records {
            let grade = record.result.grade();
            let is_expected = |(kind, expected, _): &(CheckKind, Grade, usize)| {
                (*kind, Some(*expected)) == (record.kind, grade)
            };
            match grade.filter(|_| EXPECTED.iter().any(is_expected)) {
                Some(grade) => *found.entry((record.kind, grade)).or_default() += 1,
                None => differences.push(format!("{}: {:?}", record.check, record.result)),
            }
        }
        if !result.is_complete() {
            continue;
        }
        for (kind, grade, expected) in EXPECTED {
            let found = found.get(&(kind, grade)).copied().unwrap_or_default();
            if found != expected {
                differences.push(format!("{kind}, {grade}: {found} checks, not {expected}"));
            }
        }
    }
    differences
}
