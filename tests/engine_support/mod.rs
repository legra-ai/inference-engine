//! Statements for the engine as a library, and what the command says about them.
#![allow(dead_code, reason = "each test uses some of this")]
use inference_engine::engine::{Finding, FindingDetails, ProblemKind, Severity, StatementSource};
use rdf_line_codec::{LineSyntax, RdfVersion};
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use shacl_structural_model::ShaclPath;
use std::{
    convert::Infallible,
    path::Path,
    process::{Command, Output, Stdio},
};

const SHACL: &str = "http://www.w3.org/ns/shacl#";

/// A small generator, so that each case can be run again by its number.
pub struct Choice(pub u64);
impl Choice {
    pub fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((value ^ (value >> 31)) % end as u64).unwrap()
    }
    pub fn of<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }
}
/// Reads N-Quads, one statement on a line.
pub struct Reader(LineSyntax);
impl Reader {
    pub const SCOPE: &str = "urn:test:document";

    pub fn new() -> Self {
        let scope = iri_rfc3987::Iri::parse(Self::SCOPE).unwrap();
        Self(LineSyntax::new(scope.into(), RdfVersion::V12, 200))
    }
    pub fn term(&self, text: &str) -> Term {
        let term = self.0.parse_term(text.as_bytes());
        term.unwrap_or_else(|error| panic!("{text}: {error}"))
    }
    fn quad(&self, line: &str) -> Quad {
        let line = line.strip_suffix(" .").unwrap();
        let triple = |text: &str| self.0.parse_term(format!("<<( {text} )>>").as_bytes());
        let (term, graph) = match triple(line) {
            Ok(term) => (term, GraphName::Default),
            Err(_) => {
                let (start, graph) = line.rsplit_once(' ').unwrap();
                let graph = match Subject::try_from(self.term(graph)).unwrap() {
                    Subject::Iri(iri) => GraphName::Iri(iri),
                    Subject::BlankNode(node) => GraphName::BlankNode(node),
                    Subject::Extension(never) => match never {},
                };
                (triple(start).unwrap(), graph)
            }
        };
        let Term::Triple(triple) = term else {
            panic!("{line} is no statement");
        };
        Quad::new(*triple, graph)
    }
    pub fn quads(&self, text: &str) -> Vec<Quad> {
        text.lines().map(|line| self.quad(line)).collect()
    }
}

/// Gives as many statements at a time as a test wants.
pub struct Batches<'a> {
    quads: std::slice::Iter<'a, Quad>,
    size: usize,
}
impl<'a> Batches<'a> {
    pub fn new(quads: &'a [Quad], size: usize) -> Self {
        Self {
            quads: quads.iter(),
            size,
        }
    }
}
impl StatementSource for Batches<'_> {
    type Error = Infallible;
    async fn next(&mut self) -> Result<Option<Vec<Quad>>, Infallible> {
        // A source can also have nothing for now.
        tokio::task::yield_now().await;
        let next: Vec<_> = self.quads.by_ref().take(self.size).cloned().collect();
        Ok((!next.is_empty()).then_some(next))
    }
}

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
            if object == format!("<{SHACL}ValidationResult>") {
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
            contradicts: finding.contradicts.clone(),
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
