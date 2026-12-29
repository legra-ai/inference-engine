use std::fmt;

/// A use of a property that this version does not have yet, while it has others.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UnsupportedCase {
    /// A count of the instances of several classes, of which one node can be in more than one.
    SeveralClasses,
    /// A count of different nodes from paths with different starts, or from other expressions.
    MixedSet,
    /// A count, or a condition, about nodes that depend on a count, a calculation or another condition.
    Calculated,
    /// A count for a path that can be empty and starts from what is calculated, or from an
    /// argument of a function.
    CalculatedStart,
    /// A condition that is neither a `shnex:exists` nor a function.
    Condition,
}
impl fmt::Display for UnsupportedCase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SeveralClasses => "for the instances of several classes together",
            Self::MixedSet => {
                "for a set of different nodes, unless they are constants or come from paths with \
                 the same start"
            }
            Self::Calculated => {
                "for nodes that depend on a count, a calculation or another condition"
            }
            Self::CalculatedStart => {
                "for a path that can be empty and starts from a calculated node or an argument"
            }
            Self::Condition => "with a condition that is neither a shnex:exists nor a function",
        })
    }
}
