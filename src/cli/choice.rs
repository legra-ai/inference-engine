//! What the output has: which facts, and how terms that are equal.
use clap::ValueEnum;

/// Which facts are written.
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum Emit {
    All,
    Asserted,
    Inferred,
    /// For a check.
    #[value(skip)]
    Nothing,
}
/// How the output has terms that are equal.
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum SameAs {
    /// The input as it is, and every fact once, for one of them, with which others are
    /// equal to it.
    Linked,
    /// Each fact once, for one of them, and which others are equal to it.
    Compact,
    /// Every fact for each of them.
    Expanded,
}
impl SameAs {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Compact => "compact",
            Self::Expanded => "expanded",
        }
    }
}
