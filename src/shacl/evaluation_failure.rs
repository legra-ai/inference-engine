use std::fmt;

/// Why a node expression has no result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EvaluationFailure {
    /// It is about the focus node, and a rule without a shape has none.
    NoFocusNode,
    /// It is about one node, and its `shnex:focusNode` gives several.
    SeveralFocusNodes,
    /// A class is no IRI.
    NoClass,
    /// An argument of a function gives several nodes.
    SeveralValues,
    /// The function has no result for its arguments.
    NoResult,
    /// What says whether a shape or constraint is out of use gives something else than one
    /// `true` or `false`.
    NoTruthValue,
    /// What says which shapes a value has to conform to gives a node that is no shape with a name.
    NoShape,
    /// Shapes whose expressions give shapes are nested too deeply, or without an end.
    NestedTooDeeply,
}
impl fmt::Display for EvaluationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoFocusNode => "a rule that belongs to no shape has no focus node",
            Self::SeveralFocusNodes => "a path has to start from one node, and here are several",
            Self::NoClass => "a class has to be an IRI",
            Self::SeveralValues => {
                "an argument of a function has to be one node, and here are several"
            }
            Self::NoResult => "the function has no result for its arguments",
            Self::NoShape => "the result has to be the IRI of a shape",
            Self::NestedTooDeeply => {
                "the shapes that expressions give are nested too deeply, or refer to themselves"
            }
            Self::NoTruthValue => "the result has to be true or false, and nothing else",
        })
    }
}
