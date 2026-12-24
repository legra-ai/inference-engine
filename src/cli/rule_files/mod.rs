//! Rule files: SPARQL 1.2 RL texts among the values of `--rules`.
mod choice;
mod literal;
mod program;
mod read;
pub(super) use choice::RuleChoice;
pub(super) use program::RuleFiles;
