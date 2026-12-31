//! What the nodes of the shapes graph are.

/// What a node of the shapes graph is read as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Shape,
    Rule,
    Template,
    RuleSet,
    /// Something that declares prefixes.
    Prefixes,
    /// A value of `sh:sparql`.
    Constraint,
    Component,
    Validator,
    /// One that is made of a node expression.
    Function,
}
impl Role {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Rule => "rule",
            Self::Template => "rule template",
            Self::RuleSet => "rule set",
            Self::Prefixes => "prefixes of",
            Self::Constraint => "SPARQL constraint",
            Self::Component => "constraint component",
            Self::Validator => "validator",
            Self::Function => "function",
        }
    }
}
