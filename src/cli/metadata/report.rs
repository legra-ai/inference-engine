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
    summary::ShownTerms,
};
use crate::shacl::Verdict;
use rdf_reasoning::RdfMappedDatatypeSet;
use shacl_structural_model::Severity;
use std::io;

impl FindingKind {
    const fn severity(self) -> Severity {
        if self.is_violation() {
            Severity::Violation
        } else {
            Severity::Warning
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
    /// Results and notes together.
    results: u64,
    verdict: Verdict,
    /// Terms as the messages can have them.
    terms: ShownTerms,
}
impl<'m> Report<'m> {
    pub fn start(metadata: &'m Metadata, output: &mut Output) -> io::Result<Self> {
        let out = &mut Statements::new(&metadata.run, output);
        metadata.link_quality(out)?;
        let report = metadata.product("report", out)?;
        out.state(&report, rdf::TYPE, sh::VALIDATION_REPORT)?;
        Ok(Self {
            metadata,
            report,
            results: 0,
            verdict: Verdict::new(metadata.disallowed.clone()),
            terms: ShownTerms::new(),
        })
    }
    /// State whether the data conforms, once the report has all results.
    pub fn end(self, output: &mut Output) -> io::Result<bool> {
        let out = &mut Statements::new(self.run(), output);
        for severity in self.verdict.stated() {
            let severity = NamedNode::trusted(severity.as_iri().to_owned());
            out.state(&self.report, sh::CONFORMANCE_DISALLOWS, severity)?;
        }
        let conforms = self.verdict.conforms();
        out.state(&self.report, sh::CONFORMS, Literal::from(conforms))?;
        Ok(conforms)
    }
    /// The next result, which the report has now.
    pub(super) fn add(
        &mut self,
        out: &mut Statements<'_, '_>,
        severity: &Severity,
    ) -> io::Result<NamedNode> {
        self.verdict.add(severity);
        let result = self.metadata.part("result", self.results);
        self.results += 1;
        out.state(&self.report, sh::RESULT, result.clone())?;
        out.state(&result, rdf::TYPE, sh::VALIDATION_RESULT)?;
        let severity = NamedNode::trusted(severity.as_iri().to_owned());
        out.state(&result, sh::RESULT_SEVERITY, severity)?;
        Ok(result)
    }
    /// The next note about the check, which is no result: something changes nothing.
    pub(super) fn note(
        &mut self,
        out: &mut Statements<'_, '_>,
        message: String,
    ) -> io::Result<NamedNode> {
        let note = self.untyped_note(out, message)?;
        let kind = issue::STATEMENT_WITHOUT_EFFECT;
        out.state(&note, sh::SOURCE_CONSTRAINT_COMPONENT, kind)?;
        Ok(note)
    }
    /// The next note, which gets another kind.
    pub(super) fn untyped_note(
        &mut self,
        out: &mut Statements<'_, '_>,
        message: String,
    ) -> io::Result<NamedNode> {
        let note = self.metadata.part("note", self.results);
        self.results += 1;
        out.state(&self.report, issue::HAS_NOTE, note.clone())?;
        out.state(&note, rdf::TYPE, issue::NOTE)?;
        out.state(&note, sh::RESULT_MESSAGE, Literal::string(message))?;
        Ok(note)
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
    /// Note that the run's own metadata holds personal data, by kind only. The data that is
    /// checked is not the cause, so this is no result.
    pub fn personal(&mut self, output: &mut Output, sighting: &Sighting) -> io::Result<()> {
        let out = &mut Statements::new(&self.metadata.run, output);
        let message = format!("The metadata holds {}.", sighting.kind.described());
        let note = self.untyped_note(out, message)?;
        out.state(&note, sh::FOCUS_NODE, sighting.focus.clone())?;
        out.state(&note, sh::RESULT_PATH, sighting.path.clone())?;
        let kind = issue::UNDECLARED_PERSONAL_DATA;
        out.state(&note, sh::SOURCE_CONSTRAINT_COMPONENT, kind)
    }
    /// Add statements that the selected rules do not use.
    pub fn unused(&mut self, output: &mut Output, one: &ReportedUse) -> io::Result<()> {
        let out = &mut Statements::new(&self.metadata.run, output);
        let note = self.note(out, one.unused.message())?;
        out.state_text(&note, sh::FOCUS_NODE, &one.subject)?;
        out.state_text(&note, sh::VALUE, &one.term)?;
        if let Some(graph) = &one.graph {
            out.state_text(&note, dcterms::SOURCE, graph)?;
        }
        Ok(())
    }
    /// Add the result of one finding.
    pub fn result(&mut self, output: &mut Output, reported: &ReportedFinding) -> io::Result<()> {
        let finding = &reported.finding;
        let text = |term| reported.text(term);
        let out = &mut Statements::new(&self.metadata.run, output);
        let result = self.add(out, &finding.kind.severity())?;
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
        out.state(
            &result,
            sh::SOURCE_CONSTRAINT_COMPONENT,
            NamedNode::known(finding.kind.iri()),
        )?;
        if let Some(contradicted) = finding.contradicted() {
            out.state_text(&result, sh::SOURCE_CONSTRAINT, text(contradicted))?;
        }
        let mut message = finding.kind.message(finding.datatypes);
        if let Some(hidden) = finding.hidden() {
            let shown = |term| Ok::<_, io::Error>(self.terms.shown(text(term)));
            message.push(' ');
            message.push_str(&hidden.try_map(shown)?.sentence());
        }
        let message = Literal::string(message);
        out.state(&result, sh::RESULT_MESSAGE, message)?;
        if let Some(graph) = finding.graph.name() {
            out.state_text(&result, dcterms::SOURCE, text(graph))?;
        }
        Ok(())
    }
}
