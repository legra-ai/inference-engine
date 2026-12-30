//! Runs a suite, and looks at the number of answers of each sort.
//!
//! The runner accepts any answer to a check that has an erratum, and also "not supported". It
//! cannot know how many checks there should be either. So this looks at all of that.
use owl2_conformance::conformance_core::{
    Arguments,
    index::CheckKind,
    judge::Grade,
    product::Product,
    runner::{Runner, Selection, SelectionResult},
};
use std::{collections::HashMap, process::ExitCode};

/// How many checks of a kind have which result. No other result is expected.
pub struct Expected(pub &'static [(CheckKind, Grade, usize)]);
impl Expected {
    /// Runs the checks with the arguments of the process.
    pub async fn run(&self, product: impl Product, checks: Selection) -> ExitCode {
        let arguments = Arguments::from_args();
        let run = Runner::new(product).select(checks).run(&arguments);
        let outcome = run.await.expect("the checks can run");
        eprint!("{}", outcome.summary());
        let results = outcome.results().iter();
        let differences: Vec<_> = results
            .flat_map(|result| self.differences(result))
            .collect();
        for difference in &differences {
            eprintln!("error: {difference}");
        }
        if differences.is_empty() {
            outcome.exit_code()
        } else {
            ExitCode::FAILURE
        }
    }
    /// What is not as expected. The numbers count only if all checks ran.
    fn differences(&self, result: &SelectionResult) -> Vec<String> {
        let mut differences = Vec::new();
        let mut found = HashMap::<(CheckKind, Grade), usize>::new();
        for record in &result.records {
            let grade = record.result.grade();
            let is_expected = |(kind, expected, _): &(CheckKind, Grade, usize)| {
                (*kind, Some(*expected)) == (record.kind, grade)
            };
            match grade.filter(|_| self.0.iter().any(is_expected)) {
                Some(grade) => *found.entry((record.kind, grade)).or_default() += 1,
                None => differences.push(format!("{}: {:?}", record.check, record.result)),
            }
        }
        if !result.is_complete() {
            return differences;
        }
        for (kind, grade, expected) in self.0 {
            let found = found.get(&(*kind, *grade)).copied().unwrap_or_default();
            if found != *expected {
                differences.push(format!("{kind}, {grade}: {found} checks, not {expected}"));
            }
        }
        differences
    }
}
