//! Statements for the engine as a library, and what the command says about them.
#![allow(dead_code, reason = "each test uses some of this")]
use inference_engine::engine::{Finding, FindingDetails, FindingKind, ProblemKind, Severity};
use rdf_structural_model::{GraphName, Term};
use shacl_structural_model::ShaclPath;
mod statements;
#[allow(unused_imports, reason = "each test uses some of this")]
pub use statements::{Batches, Choice, Reader};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
};

const SHACL: &str = "http://www.w3.org/ns/shacl#";

pub fn command(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
/// What the command wrote, with the labels of blank nodes as they are in its only input.
pub fn written(output: &Output) -> String {
    let text = std::str::from_utf8(&output.stdout).unwrap();
    text.replace("_:input0_", "_:")
}

/// What a report says about one problem.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reported {
    pub kind: String,
    severity: String,
    message: String,
    focus: Option<Term>,
    path: Option<Term>,
    value: Option<Term>,
    contradicts: Option<Term>,
    shape: Option<Term>,
    graph: Option<Term>,
}
impl Reported {
    /// The problems of a report, in its order.
    pub fn all(report: &str, reader: &Reader) -> Vec<Self> {
        let mut all: Vec<(String, Self)> = Vec::new();
        for line in report.lines() {
            // The last one is the graph of the metadata.
            let (statement, _) = line.rsplit_once(" <urn:uuid:").unwrap();
            let (subject, rest) = statement.split_once(' ').unwrap();
            let (predicate, object) = rest.split_once(' ').unwrap();
            let predicate = predicate.trim_matches(['<', '>']);
            let is_note = object == "<https://ekgf.org/ontology/data-quality#Note>";
            if is_note || object == format!("<{SHACL}ValidationResult>") {
                all.push((subject.to_owned(), Self::default()));
            }
            let Some((_, result)) = all.last_mut().filter(|(name, _)| name == subject) else {
                continue;
            };
            let iri = || object.trim_matches(['<', '>']).to_owned();
            let term = || Some(reader.term(object));
            match predicate.strip_prefix(SHACL).unwrap_or(predicate) {
                "sourceConstraintComponent" => result.kind = iri(),
                "resultSeverity" => result.severity = iri().replace(SHACL, ""),
                // A shape can have several.
                "resultMessage" if !result.message.is_empty() => {}
                "resultMessage" => {
                    let Some(Term::Literal(message)) = term() else {
                        panic!("{object} is no message");
                    };
                    result.message = message.lexical().to_owned();
                }
                "focusNode" => result.focus = term(),
                "resultPath" => result.path = term(),
                "value" => result.value = term(),
                "sourceShape" => result.shape = term(),
                "sourceConstraint" => result.contradicts = term(),
                "http://purl.org/dc/terms/source" => result.graph = term(),
                _ => {}
            }
        }
        all.into_iter().map(|(_, result)| result).collect()
    }
}
impl From<&Finding> for Reported {
    fn from(finding: &Finding) -> Self {
        let unresolved = ProblemKind::TooManyContradictingTerms.iri();
        let message = match finding.kind.iri() == unresolved {
            // The command names its option.
            true => finding
                .message
                .replace("within the memory limit", "with this --max-memory"),
            false => finding.message.clone(),
        };
        Self {
            kind: finding.kind.iri().to_owned(),
            severity: match finding.kind.severity() {
                // A note about the check is no result, and has none.
                _ if finding.kind == FindingKind::WithoutEffect
                    || finding.kind == FindingKind::EndlessRules =>
                {
                    ""
                }
                Severity::Violation => "Violation",
                Severity::Warning => "Warning",
                Severity::Information => "Info",
            }
            .to_owned(),
            message,
            focus: Some(finding.focus.clone()),
            path: finding.path.clone().map(|path| match path {
                ShaclPath::Predicate(property) => Term::Iri(property),
                path => panic!("no test here has the path {path}"),
            }),
            value: finding.value.clone(),
            contradicts: match &finding.details {
                FindingDetails::Shape(details) => details.constraint.clone(),
                _ => finding.contradicts.clone(),
            },
            shape: match &finding.details {
                FindingDetails::Shape(details) => Some(details.shape.clone()),
                _ => None,
            },
            graph: match finding.graph.clone() {
                GraphName::Default => None,
                GraphName::Iri(iri) => Some(Term::Iri(iri)),
                GraphName::BlankNode(node) => Some(Term::BlankNode(node)),
                GraphName::Extension(never) => match never {},
            },
        }
    }
}
