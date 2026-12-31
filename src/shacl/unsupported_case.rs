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
    /// A condition that is neither a `shnex:exists` nor a function.
    Condition,
    /// An argument of `coalesce`, `if`, `&&` or `||` that is a list, if the data decides how many
    /// nodes it has.
    ListWithErrors,
    /// An argument of these functions with a part that fails for some focus nodes only.
    PartWithErrors,
    /// One value for several nodes, of which one is a new term.
    NewTerm,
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
            Self::Condition => "with a condition that is neither a shnex:exists nor a function",
            Self::ListWithErrors => {
                "in an argument of coalesce, if, && or ||, unless the number of nodes is known"
            }
            Self::PartWithErrors => {
                "in an argument of coalesce, if, && or ||, if a part of it fails for some nodes only"
            }
            Self::NewTerm => "for several nodes with a new term of uuid, struuid or bnode",
        })
    }
}
