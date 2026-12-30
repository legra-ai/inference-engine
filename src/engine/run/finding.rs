//! What a caller gets to know about a problem.
use super::error::OverturnedRule;
use crate::engine::{
    ShapesRefusal,
    finding::{FindingKind as ProblemKind, HiddenTerms},
    unused::UnusedReason,
};
use iri_rfc3987::Iri;
use rdf_reasoning::RdfMappedDatatypeSet;
use rdf_structural_model::{GraphName, Literal, Term, Triple};
use shacl_structural_model::{self as shacl, ShaclPath};

/// Something that a run found, about one place in the data.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Finding {
    /// What kind of finding this is.
    pub kind: FindingKind,
    /// One or two sentences about it. For a shape with messages of its own it is the first one.
    ///
    /// It can have names and values from the data, such as an e-mail address that is the name of
    /// a node. The command withholds those that look like personal data, but this message does
    /// not. So take care before you write it to a log.
    pub message: String,
    /// What the message is made of, besides the terms.
    pub details: FindingDetails,
    /// The term that the finding is about.
    pub focus: Term,
    /// The property that leads from the focus to the value. For a shape it can be a longer path.
    pub path: Option<ShaclPath>,
    /// The value with the problem, the term of OWL that has no effect, or the shapes that were
    /// not loaded.
    pub value: Option<Term>,
    /// The class, property, restriction or assertion that the statement contradicts.
    pub contradicts: Option<Term>,
    /// The statement that shows the problem. `None` if there is none, or if it is no RDF, as
    /// one that rules derived about a literal.
    pub statement: Option<FoundStatement>,
    /// Terms with the problem that the statement does not show: the two that a key or property
    /// makes equal, or a literal inside a triple term. The message names them too.
    ///
    /// A statement can make many terms equal that are different. Then each term is shown with
    /// the first term that it cannot equal, and not with all of them.
    pub hidden: Option<HiddenTerms<Term>>,
    /// The graph that was checked.
    pub graph: GraphName,
}

impl Finding {
    /// The severity of the result for it in a report. `None` if it is a note about the check.
    pub(super) fn result_severity(&self) -> Option<shacl::Severity> {
        if matches!(
            self.kind,
            FindingKind::WithoutEffect | FindingKind::EndlessRules
        ) {
            return None;
        }
        Some(match &self.details {
            FindingDetails::Shape(details) => details.severity.clone(),
            _ if self.kind.severity() == Severity::Violation => shacl::Severity::Violation,
            _ => shacl::Severity::Warning,
        })
    }
    /// How often a report has it.
    pub(super) const fn times(&self) -> u64 {
        match &self.details {
            FindingDetails::Shape(details) => details.times,
            _ => 1,
        }
    }
}

/// A statement that shows a problem.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoundStatement {
    /// The statement itself.
    pub triple: Triple,
    /// Whether the graph has it in the input, with these terms. Otherwise it was derived, and
    /// no source says it in these words.
    pub is_stated: bool,
}

/// The kinds of finding.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FindingKind {
    /// The data is wrong, or something could not be checked.
    Problem(ProblemKind),
    /// A shape does not hold for a node.
    Shape(ViolatedConstraint),
    /// The input has shapes, and none was used, as one of them cannot be.
    UnusedShapes,
    /// The input has SHACL rules, and none was applied, as one of them cannot be.
    UnusedRules,
    /// A later fact made a `NOT` of a rule false, or changed a `GROUP`, so that no result with
    /// the rule is right. The graph has what follows without the rules of the caller or of the
    /// shapes graph.
    OverturnedRule,
    /// Statements that change nothing: with a term of OWL that the selected rules do not use,
    /// with a link to shapes that were not loaded, or with a term of SHACL that is ignored. This
    /// is a note about the check, and no result in a report.
    WithoutEffect,
    /// SHACL rules can go on for ever to give each other new terms, or one of them itself. It is
    /// told before the rules run, and is a note too.
    EndlessRules,
}
/// Which part of a shape does not hold.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ViolatedConstraint {
    pub(super) component: String,
    pub(super) severity: Severity,
}
impl ViolatedConstraint {
    /// The IRI of the constraint component, such as that of `sh:minCount`, or one that the shapes
    /// graph declares.
    #[must_use]
    pub fn component(&self) -> &str {
        &self.component
    }
}
impl FindingKind {
    pub(crate) const OVERTURNED_RULE: &str =
        "https://ekgf.org/ontology/data-quality#RuleOverturnedByLaterFacts";

    pub(crate) const ENDLESS_RULES: &str = "https://ekgf.org/ontology/data-quality#RulesMayNotEnd";

    /// The IRI of the kind, in the EKGF Data Quality Ontology or in SHACL.
    #[must_use]
    pub fn iri(&self) -> &str {
        match self {
            Self::Problem(kind) => kind.iri(),
            Self::Shape(constraint) => &constraint.component,
            Self::OverturnedRule => Self::OVERTURNED_RULE,
            Self::EndlessRules => Self::ENDLESS_RULES,
            Self::UnusedShapes | Self::UnusedRules | Self::WithoutEffect => {
                "https://ekgf.org/ontology/data-quality#StatementWithoutEffect"
            }
        }
    }
    /// A short name for people.
    #[must_use]
    pub const fn title(&self) -> &'static str {
        match self {
            Self::Problem(kind) => kind.title(),
            Self::Shape(constraint) => match constraint.severity {
                Severity::Violation => "Violation of a shape",
                Severity::Warning => "Warning of a shape",
                Severity::Information => "Note of a shape",
            },
            Self::UnusedShapes => "Shapes not used",
            Self::UnusedRules => "Rules not used",
            Self::OverturnedRule => "Rule overturned by later facts",
            Self::WithoutEffect => "Statement without effect",
            Self::EndlessRules => "Rules that may not end",
        }
    }
    /// How serious it is.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        match self {
            Self::Problem(kind) if kind.is_violation() => Severity::Violation,
            Self::Shape(constraint) => constraint.severity,
            Self::OverturnedRule => Severity::Violation,
            Self::Problem(_) | Self::UnusedShapes | Self::UnusedRules => Severity::Warning,
            Self::WithoutEffect | Self::EndlessRules => Severity::Information,
        }
    }
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Severity {
    /// Nothing is wrong. Shapes can have severities of their own, which are here too.
    Information,
    /// Something could not be checked.
    Warning,
    /// The data is wrong.
    Violation,
}

/// What the message of a finding is made of, as values.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FindingDetails {
    /// Nothing but the terms.
    None,
    /// The datatypes that conflict with the value.
    Datatypes(RdfMappedDatatypeSet),
    /// A shape that does not hold.
    Shape(Box<ShapeDetails>),
    /// Why no shape, or no SHACL rule, of the input was used.
    UnusedShapes(ShapesRefusal),
    /// The rule that later facts overturned, and these facts.
    OverturnedRule(Box<OverturnedRule>),
    /// Links to shapes that were not loaded, of which the finding has the first.
    NotLoaded {
        /// How many there are with this property.
        statements: u64,
    },
    /// A constraint component that has no effect for a shape, as the shape has no value for a
    /// parameter, or the component has no query for such shapes.
    IgnoredComponent {
        /// The component.
        component: Iri<String>,
    },
    /// A property of a node of the shapes graph has no effect: the path of the finding. SHACL has
    /// it for other things, or not at all, or it is not supported yet: on a shape that nothing
    /// uses, or as something that would only add to the results. Or it names a shape, the value
    /// of the finding, about which the shapes graph says nothing.
    IgnoredProperty,
    /// A variable in the template of a SHACL rule that no pattern of its query gives a value, so
    /// that the triples with it are never made.
    UnboundVariable {
        /// Its name, without `?`.
        variable: String,
    },
    /// SHACL rules that may go on for ever.
    EndlessRules {
        /// All of them. The first one is the focus of the finding.
        // bounded: the rules of the shapes graph.
        rules: Vec<Term>,
    },
    /// Statements that the selected rules do not use.
    WithoutEffect {
        /// How many there are in the graph, with this term and for this reason.
        statements: u64,
        /// Why the rules do not use them.
        reason: UnusedReason,
    },
}
/// The shape that a node violates.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ShapeDetails {
    /// The node of the shape: the IRI or blank node that has the constraint.
    pub shape: Term,
    /// The violated constraint, if it is a query or an expression: the value of `sh:sparql` or
    /// `sh:expression`. For `sh:nodeByExpression` it is the shape that the expression gives and
    /// the value does not conform to. `None` for other constraints.
    pub constraint: Option<Term>,
    /// The severity that the shape has.
    pub severity: shacl::Severity,
    /// All messages of the shape, in every language, or one that the engine made.
    // bounded: by the shape.
    pub messages: Vec<Literal>,
    /// How often SHACL counts this result: more than once if several nodes lead to the
    /// focus node through nested shapes, or as `sh:uniqueLang` counts each language. A report
    /// has the result as often, up to 1,000 times, and then a note with this number. The largest
    /// `u64` stands for all numbers above it, too.
    pub times: u64,
}
