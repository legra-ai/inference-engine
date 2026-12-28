//! Writes the metadata of a run.
use super::{describe::Metadata, report::Report};
use crate::cli::{
    output::{Output, Style},
    overturned::RuleOrigin,
    store::Results,
    writer::Writer,
};
use crate::engine::{RulesOutcome, ShaclOutcome, ShapesOutcome};
use std::io;

/// What the metadata of a run says.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::cli) struct Described {
    pub statements: u64,
    /// What `sh:conforms` says, if there is a report.
    pub conforms: Option<bool>,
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
        if self.has_report() {
            let mut report = Report::start(self, &mut output)?;
            for sighting in &sightings {
                report.personal(&mut output, sighting)?;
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
            if let RulesOutcome::Applied(_, unmade) = &shacl.rules {
                for one in unmade {
                    report.unmade(&mut output, one)?;
                }
            }
            match &shacl.shapes {
                ShapesOutcome::None => {}
                ShapesOutcome::Refused(refusal) => report.refused(&mut output, "shape", refusal)?,
                ShapesOutcome::Checked(validated) => {
                    let mut found = validated.results.read();
                    while let Some(result) = found.next().await? {
                        // One by one, as there can be more of them than memory has room for.
                        for _ in 0..result.times() {
                            report.shape(&mut output, &result)?;
                            Self::pass_on(&mut output, writer).await?;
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
