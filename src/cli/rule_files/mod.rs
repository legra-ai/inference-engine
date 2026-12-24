//! Rule files: SPARQL 1.2 RL texts among the values of `--rules`.
mod choice;
mod literal;
mod program;
mod read;
mod terms;
pub(super) use choice::RuleChoice;
pub(super) use program::RuleFiles;
pub(super) use terms::NamedTerm;
