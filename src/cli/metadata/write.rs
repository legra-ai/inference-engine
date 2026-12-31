//! Writes the metadata of a run.
use super::{describe::Metadata, personal::PersonalKind, report::Report};
use crate::cli::{
    output::{Output, Style},
    overturned::RuleOrigin,
    store::Results,
    writer::Writer,
};
use crate::engine::{Repeats, RulesOutcome, ShaclOutcome, ShapesOutcome};
use std::{collections::BTreeSet, io};

/// What the metadata of a run says.
#[derive(Clone, Debug, Default)]
pub(in crate::cli) struct Described {
    pub statements: u64,
    /// What `sh:conforms` says, if there is a report.
    pub conforms: Option<bool>,
    /// The kinds of personal data that the notes of the report warn about.
    // bounded: by the kinds that there are.
    personal: BTreeSet<PersonalKind>,
}
impl Described {
    /// Tells people that the metadata has personal data, by kind only.
    pub fn warning(&self) -> Option<String> {
        let kinds: Vec<_> = self.personal.iter().map(|kind| kind.described()).collect();
        (!kinds.is_empty()).then(|| {
            format!(
                "the metadata of this run holds {}: see the notes in the report",
                kinds.join(", ")
            )
        })
    }
}
impl Metadata {
    /// Returns how many statements there are, and what they say.
    pub async fn write(
        &self,
        results: &Results,
        shacl: &ShaclOutcome,
        origin: &RuleOrigin,
        style: Style,
        writer: &Writer,
    ) -> io::Result<Described> {
        let mut output = Output::new(style);
        let mut statements = self.statements(&mut output);
        self.describe(&mut statements)?;
        let sightings = statements.into_sightings();
        let mut conforms = None;
        let mut personal = BTreeSet::new();
        if self.has_report() {
            let mut report = Report::start(self, &mut output)?;
            for sighting in &sightings {
                report.personal(&mut output, sighting)?;
                personal.insert(sighting.kind);
            }
            let mut findings = results.findings();
            while let Some(finding) = findings.next().await? {
                report.result(&mut output, &finding)?;
                Self::pass_on(&mut output, writer).await?;
            }
            let mut overturned = results.overturned();
            while let Some(found) = overturned.next().await? {
                report.overturned(&mut output, &found, origin)?;
                Self::pass_on(&mut output, writer).await?;
            }
            if let RulesOutcome::Refused(refusal) = &shacl.rules {
                report.refused(&mut output, "SHACL rule", refusal)?;
            }
            if let RulesOutcome::Applied(applied) = &shacl.rules {
                for one in &applied.unmade {
                    report.unmade(&mut output, one)?;
                }
                for one in &applied.endless {
                    report.endless(&mut output, one)?;
                }
            }
            match &shacl.shapes {
                ShapesOutcome::None => {}
                ShapesOutcome::Refused(refusal) => report.refused(&mut output, "shape", refusal)?,
                ShapesOutcome::Checked(validated) => {
                    let mut found = validated.results.read();
                    while let Some(result) = found.next().await? {
                        let repeats = Repeats::new(result.times());
                        for _ in 0..repeats.written() {
                            report.shape(&mut output, &result)?;
                            Self::pass_on(&mut output, writer).await?;
                        }
                        if let Some(message) = repeats.note() {
                            report.repeated(&mut output, &result, message)?;
                        }
                    }
                    for links in &validated.unfollowed {
                        report.unfollowed(&mut output, links)?;
                    }
                    for ignored in &validated.ignored {
                        report.ignored(&mut output, ignored)?;
                        Self::pass_on(&mut output, writer).await?;
                    }
                }
            }
            // What the rules do not use comes after all problems.
            let mut unused = results.unused();
            while let Some(one) = unused.next().await? {
                report.unused(&mut output, &one)?;
                Self::pass_on(&mut output, writer).await?;
            }
            conforms = Some(report.end(&mut output)?);
        }
        writer.write(output.bytes).await?;
        Ok(Described {
            statements: output.metadata,
            conforms,
            personal,
        })
    }
    /// Write what there is, once it is much.
    async fn pass_on(output: &mut Output, writer: &Writer) -> io::Result<()> {
        const PART: usize = 64 * 1024;
        if output.bytes.len() < PART {
            return Ok(());
        }
        writer.write(std::mem::take(&mut output.bytes)).await
    }
}
