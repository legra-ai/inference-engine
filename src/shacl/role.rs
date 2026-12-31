//! What the nodes of the shapes graph are.

/// What a node of the shapes graph is read as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Shape,
    // Only the engine reads what follows.
    #[cfg(feature = "engine")]
    Rule,
    #[cfg(feature = "engine")]
    Template,
    #[cfg(feature = "engine")]
    RuleSet,
    /// Something that declares prefixes.
    #[cfg(feature = "engine")]
    Prefixes,
    /// A value of `sh:sparql`.
    #[cfg(feature = "engine")]
    Constraint,
    #[cfg(feature = "engine")]
    Component,
    #[cfg(feature = "engine")]
    Validator,
    /// One that is made of a node expression.
    #[cfg(feature = "engine")]
    Function,
}
impl Role {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            #[cfg(feature = "engine")]
            Self::Rule => "rule",
            #[cfg(feature = "engine")]
            Self::Template => "rule template",
            #[cfg(feature = "engine")]
            Self::RuleSet => "rule set",
            #[cfg(feature = "engine")]
            Self::Prefixes => "prefixes of",
            #[cfg(feature = "engine")]
            Self::Constraint => "SPARQL constraint",
            #[cfg(feature = "engine")]
            Self::Component => "constraint component",
            #[cfg(feature = "engine")]
            Self::Validator => "validator",
            #[cfg(feature = "engine")]
            Self::Function => "function",
        }
    }
}
