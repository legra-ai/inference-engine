use std::fmt;

/// How a value breaks the rules of SHACL.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum IllFormed {
    /// It can have only one value.
    SeveralValues,
    /// Its value is no IRI.
    NoIri,
    /// Its value is no literal.
    NoLiteral,
    /// Its value is a literal, where a shape has to be.
    NoShape,
    /// Its value is no valid literal of this datatype.
    NotA(&'static str),
    /// Its value is no list, or a list that is not complete or without an end.
    NoList,
    /// Its value is none of the node kinds.
    NoNodeKind,
    /// Only a property shape can have it.
    OnlyForProperties,
    /// The path of the shape has to be a single property.
    OnlyForPredicates,
    /// The shape is a node shape and has a path.
    PathOfNodeShape,
    /// It has to be there.
    Missing,
    /// The shape is a class as well, and so needs an IRI.
    ClassWithoutIri,
    /// The shape is a literal or a triple term.
    NoNode,
    /// SHACL does not have it. It may be misspelled.
    UnknownTerm,
    /// It has no effect without `sh:pattern`.
    FlagsAlone,
    /// It has no effect without `sh:reifierShape`.
    RequiredAlone,
    /// The path of the shape has to be a property.
    LongPath,
    /// Another declaration has the same name with another meaning.
    Conflict,
    /// The last part of its IRI cannot be the name of a variable, or has a meaning of its own.
    NoParameterName,
    /// It is a template and no subclass of `sh:Rule`.
    NoRuleClass,
    /// The `sh:ruleProcessor` of the rule set decides it.
    UpToProcessor,
    /// Its value is no node expression.
    NoExpression,
    /// The node expression is one that does not have it.
    NoPart,
    /// Its value is no property path.
    NoPath,
    /// The function takes fewer or more arguments.
    Arguments,
    /// The query has another form than `SELECT` or `ASK`, as its property says.
    QueryForm,
    /// The query of a node expression does not select one variable.
    OneVariable,
    /// The query does not select `$this`.
    NoFocusNode,
    /// Nothing uses the shape as a SPARQL constraint.
    NoConstraint,
    /// SHACL has the property itself.
    OfTheStandard,
}
impl fmt::Display for IllFormed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SeveralValues => "can have only one value",
            Self::NoIri => "needs an IRI",
            Self::NoLiteral => "needs a literal",
            Self::NoShape => "needs a shape",
            Self::NotA(datatype) => return write!(f, "needs a valid {datatype}"),
            Self::NoList => "needs a complete list",
            Self::NoNodeKind => "needs a node kind such as sh:IRI",
            Self::OnlyForProperties => "needs a shape with sh:path",
            Self::OnlyForPredicates => "needs a sh:path that is a single property",
            Self::PathOfNodeShape => "cannot be used for a sh:NodeShape",
            Self::Missing => "is missing",
            Self::ClassWithoutIri => "needs an IRI, as the shape is a class",
            Self::NoNode => "needs an IRI or a blank node",
            Self::UnknownTerm => "is no term of SHACL",
            Self::FlagsAlone => "has no effect without sh:pattern",
            Self::RequiredAlone => "has no effect without sh:reifierShape",
            Self::LongPath => "needs a shape whose sh:path is a single property",
            Self::Conflict => "has the same name as another one, with another meaning",
            Self::NoParameterName => "cannot be the name of a parameter",
            Self::NoRuleClass => "has to say that a rule template is a subclass of sh:Rule",
            Self::UpToProcessor => {
                "cannot be used here, as the sh:ruleProcessor of the rule set decides it"
            }
            Self::NoExpression => "needs a node expression",
            Self::NoPart => "is no part of the node expression that has it",
            Self::NoPath => "needs a property path",
            Self::Arguments => "has too few or too many arguments",
            Self::QueryForm => "needs a query that starts with SELECT, or with ASK for sh:ask",
            Self::OneVariable => "needs a query that starts with SELECT and names one variable",
            Self::NoFocusNode => "needs a query that selects $this",
            Self::OfTheStandard => "is a property of SHACL itself, which keeps its meaning",
            Self::NoConstraint => "has no effect here, as no sh:sparql leads to it",
        })
    }
}
