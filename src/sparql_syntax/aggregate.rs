use super::Variable;
use std::fmt;

/// A function over the solutions of a group.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AggregateFunction {
    /// How many there are.
    Count,
    /// The smallest value.
    Min,
    /// The largest value.
    Max,
    /// The sum of the values.
    Sum,
}
impl AggregateFunction {
    /// Every function.
    pub const ALL: &'static [Self] = &[Self::Count, Self::Min, Self::Max, Self::Sum];

    /// The keyword.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Count => "COUNT",
            Self::Min => "MIN",
            Self::Max => "MAX",
            Self::Sum => "SUM",
        }
    }
    pub(super) fn named(word: &str) -> Option<Self> {
        let mut all = Self::ALL.iter().copied();
        all.find(|function| function.keyword().eq_ignore_ascii_case(word))
    }
}
impl fmt::Display for AggregateFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What an aggregate function reads from each solution.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum AggregateArgument {
    /// `*`: the whole solution. Only `COUNT` has this.
    Solutions,
    /// The value of a variable.
    Variable(Variable),
}

impl AggregateArgument {
    /// The variable, unless it is the whole solution.
    #[must_use]
    pub const fn variable(&self) -> Option<&Variable> {
        match self {
            Self::Solutions => None,
            Self::Variable(variable) => Some(variable),
        }
    }
}

/// The use of an aggregate function.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct AggregateCall {
    /// The function.
    pub function: AggregateFunction,
    /// Whether equal arguments count once. Only `COUNT` has this.
    pub distinct: bool,
    /// What it reads.
    pub argument: AggregateArgument,
}
