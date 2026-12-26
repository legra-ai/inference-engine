//! One value of `--rules`.
use crate::cli::profile::RuleSet;
use crate::reasoning::ProfileError;
use std::{fmt, path::PathBuf, str::FromStr};

/// The name of a set of rules, or a file with rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) enum RuleChoice {
    Named(RuleSet),
    File(PathBuf),
    /// No rule set, so that only SHACL rules run.
    None,
}
impl RuleChoice {
    const NONE: &str = "none";
    /// The extension of a file with SPARQL 1.2 RL rules.
    const EXTENSION: &str = "srl";

    /// Whether a value is a path: names of rule sets have no extension and no folder.
    fn is_path(value: &str) -> bool {
        let extension = PathBuf::from(value);
        let extension = extension.extension();
        extension.is_some_and(|extension| extension.eq_ignore_ascii_case(Self::EXTENSION))
            || value.contains(std::path::is_separator)
    }
}
impl FromStr for RuleChoice {
    type Err = RuleChoiceError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if Self::is_path(value) {
            return Ok(Self::File(value.into()));
        }
        if value == Self::NONE {
            return Ok(Self::None);
        }
        value.parse().map(Self::Named).map_err(RuleChoiceError)
    }
}

/// A value that is neither.
#[derive(Debug)]
pub(in crate::cli) struct RuleChoiceError(ProfileError);
impl fmt::Display for RuleChoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}; a file with SPARQL 1.2 RL rules has the extension .{} or is a path such as \
             ./my-rules",
            self.0,
            RuleChoice::EXTENSION
        )
    }
}
impl std::error::Error for RuleChoiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_file_has_the_extension_or_a_folder() {
        for path in ["a.srl", "A.SRL", "./rules", "rules/a.txt"] {
            let choice: RuleChoice = path.parse().unwrap();
            assert_eq!(choice, RuleChoice::File(path.into()));
        }
        assert_eq!("none".parse::<RuleChoice>().unwrap(), RuleChoice::None);
        assert!(matches!("rdfs".parse(), Ok(RuleChoice::Named(_))));
        for unknown in ["my-rules.dl", "srl", "nothing", "-"] {
            let error = unknown.parse::<RuleChoice>().unwrap_err().to_string();
            assert!(error.contains(unknown) && error.contains(".srl"), "{error}");
        }
    }
}
