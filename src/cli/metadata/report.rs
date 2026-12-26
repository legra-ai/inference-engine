//! Findings as a SHACL validation report.
use super::{
    describe::{Metadata, Run, Statements},
    personal::Sighting,
    vocab::{dcterms, issue, sh},
};
use crate::cli::rdf::{Literal, NamedNode, vocab::rdf};
use crate::cli::{
    finding::{FindingKind, FindingPath},
    output::Output,
    store::{ReportedFinding, ReportedUse},
};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::io;

impl FindingKind {
    const fn severity(self) -> NamedNode {
        if self.is_violation() {
            sh::VIOLATION
        } else {
            sh::WARNING
        }
    }
    /// The message of the command, which can name its options.
    fn message(self, datatypes: RdfMappedDatatypeSet) -> String {
        let sentence = self.sentence(datatypes);
        match self {
            Self::TooManyContradictingTerms => {
                sentence.replace("within the memory limit", "with this --max-memory")
            }
            _ => sentence,
        }
    }
}

/// Writes one report, result by result.
pub(super) struct Report<'m> {
    metadata: &'m Metadata,
    report: NamedNode,
    results: u64,
}
impl<'m> Report<'m> {
    pub fn start(metadata: &'m Metadata, output: &mut Output, conforms: bool) -> io::Result<Self> {
        let out = &mut Statements::new(&metadata.run, output);
        metadata.link_quality(out)?;
        let report = metadata.product("report", out)?;
        out.state(&report, rdf::TYPE, sh::VALIDATION_REPORT)?;
        out.state(&report, sh::CONFORMS, Literal::from(conforms))?;
        // By default a result of any severity would count, also mere information.
        for severity in [sh::VIOLATION, sh::WARNING] {
            out.state(&report, sh::CONFORMANCE_DISALLOWS, severity)?;
        }
        Ok(Self {
            metadata,
            report,
            results: 0,
        })
    }
    /// The next result, which the report has now.
    pub(super) fn add(&mut self, out: &mut Statements<'_, '_>) -> io::Result<NamedNode> {
        let result = self.metadata.part("result", self.results);
        self.results += 1;
        out.state(&self.report, sh::RESULT, result.clone())?;
        out.state(&result, rdf::TYPE, sh::VALIDATION_RESULT)?;
        Ok(result)
    }
    /// The number of the result that was added last.
    pub(super) const fn latest(&self) -> u64 {
        self.results - 1
    }
    pub(super) const fn run(&self) -> &'m Run {
        &self.metadata.run
    }
    pub(super) const fn node(&self) -> &NamedNode {
        &self.report
    }
    /// Warn that the run's own metadata holds personal data, by kind only.
    pub fn personal(&mut self, output: &mut Output, sighting: &Sighting) -> io::Result<()> {
        let out = &mut Statements::new(&self.metadata.run, output);
        let result = self.add(out)?;
        out.state(&result, sh::FOCUS_NODE, sighting.focus.clone())?;
        out.state(&result, sh::RESULT_PATH, sighting.path.clone())?;
        out.state(&result, sh::RESULT_SEVERITY, sh::WARNING)?;
        out.state(
            &result,
            sh::SOURCE_CONSTRAINT_COMPONENT,
            issue::UNDECLARED_PERSONAL_DATA,
        )?;
        let message = Literal::string(sighting.kind.message());
        out.state(&result, sh::RESULT_MESSAGE, message)
    }
    /// Add statements that the selected rules do not use.
    pub fn unused(&mut self, output: &mut Output, one: &ReportedUse) -> io::Result<()> {
        let out = &mut Statements::new(&self.metadata.run, output);
        let result = self.add(out)?;
        out.state_text(&result, sh::FOCUS_NODE, &one.subject)?;
        out.state_text(&result, sh::VALUE, &one.term)?;
        out.state(&result, sh::RESULT_SEVERITY, sh::INFO)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&result, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        let message = Literal::string(one.unused.message());
        out.state(&result, sh::RESULT_MESSAGE, message)?;
        if let Some(graph) = &one.graph {
            out.state_text(&result, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
    /// Add the result of one finding.
    pub fn result(&mut self, output: &mut Output, reported: &ReportedFinding) -> io::Result<()> {
        let finding = &reported.finding;
        let text = |term| reported.text(term);
        let out = &mut Statements::new(&self.metadata.run, output);
        let result = self.add(out)?;
        out.state_text(&result, sh::FOCUS_NODE, text(finding.focus()))?;
        match finding.path() {
            Some(FindingPath::Term(path)) => {
                out.state_text(&result, sh::RESULT_PATH, text(path))?;
            }
            Some(FindingPath::Type) => out.state(&result, sh::RESULT_PATH, rdf::TYPE)?,
            None => {}
        }
        if let Some(value) = finding.value() {
            out.state_text(&result, sh::VALUE, text(value))?;
        }
        out.state(&result, sh::RESULT_SEVERITY, finding.kind.severity())?;
        out.state(
            &result,
            sh::SOURCE_CONSTRAINT_COMPONENT,
            NamedNode::known(finding.kind.iri()),
        )?;
        if let Some(contradicted) = finding.contradicted() {
            out.state_text(&result, sh::SOURCE_CONSTRAINT, text(contradicted))?;
        }
        let message = Literal::string(finding.kind.message(finding.datatypes));
        out.state(&result, sh::RESULT_MESSAGE, message)?;
        if let Some(graph) = finding.graph.name() {
            out.state_text(&result, dcterms::SOURCE, text(graph))?;
        }
        Ok(())
    }
}
