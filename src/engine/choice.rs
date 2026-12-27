//! What the output has: which facts, and how terms that are equal.
/// Which facts are written.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub(crate) enum Emit {
    All,
    Asserted,
    Inferred,
    /// For a check.
    #[cfg_attr(feature = "cli", value(skip))]
    Nothing,
}
impl Emit {
    /// Whether facts are written that are inferred, or that are not.
    pub fn accepts(self, inferred: bool) -> bool {
        match self {
            Self::All => true,
            Self::Asserted => !inferred,
            Self::Inferred => inferred,
            Self::Nothing => false,
        }
    }
}
/// How the output has terms that are equal.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum SameAs {
    /// The input as it is, and every fact once, for one of them, with which others are
    /// equal to it.
    Linked,
    /// Each fact once, for one of them, and which others are equal to it.
    Compact,
    /// Every fact for each of them.
    Expanded,
}
impl SameAs {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Compact => "compact",
            Self::Expanded => "expanded",
        }
    }
}

/// Who sees the inferred facts, besides the output.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ShownTo {
    #[default]
    Nobody,
    /// Shapes, whose literals are in the dictionary.
    Shapes,
    /// Shapes with queries, which can name and make other literals.
    Queries,
}
