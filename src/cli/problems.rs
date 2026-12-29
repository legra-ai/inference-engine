//! Says on stderr what is wrong with the data.
use super::{args::Args, check::Purpose, metadata::Described, summary::Summary};
use crate::{
    engine::{RulesOutcome, Seen, ShaclOutcome, ShapesOutcome, store::Statistics},
    shacl::Ignored,
};
use std::io;

/// Everything that a run found.
pub(super) struct Problems<'a> {
    pub args: &'a Args,
    pub statistics: &'a Statistics,
    pub shacl: &'a ShaclOutcome,
    /// How many graphs have no conclusions of the user's rules.
    pub without_rules: u64,
    /// What the report says.
    pub described: &'a Described,
}
impl Problems<'_> {
    /// How many there are, by kind, and the first ones.
    pub async fn print(&self, summary: &Summary) -> io::Result<()> {
        self.print_found(summary).await?;
        // Also with --quiet, as is each other warning.
        if let Some(warning) = self.described.warning() {
            eprintln!("{warning}");
        }
        let is_check = self.args.purpose == Purpose::Check;
        if is_check && self.described.conforms == Some(false) && !self.fail_a_check() {
            eprintln!(
                "sh:conforms is false in the report; the check passes, as there is no violation: \
                 see --conformance-disallows"
            );
        }
        Ok(())
    }
    async fn print_found(&self, summary: &Summary) -> io::Result<()> {
        let findings = &self.statistics.findings;
        let is_check = self.args.purpose == Purpose::Check;
        let (counts, first) = match &self.shacl.shapes {
            ShapesOutcome::Checked(validated) => (validated.counts, &validated.first[..]),
            _ => Default::default(),
        };
        self.print_use();
        let total = findings.total() + counts.total() + self.without_rules;
        if total == 0 {
            if is_check && !self.args.quiet && !self.shacl.is_refused() {
                eprintln!("no data quality findings");
            }
            return Ok(());
        }
        let count = match total {
            1 => "1 data quality finding".to_owned(),
            many => format!("{many} data quality findings"),
        };
        let effect = match self.args.purpose {
            Purpose::Infer => findings.effect(self.args.rules().equality()),
            Purpose::Check => "",
        };
        eprintln!("{count}{effect}");
        for (kind, count) in findings.iter() {
            eprintln!("  {}", kind.counted(count));
        }
        match self.without_rules {
            0 => {}
            1 => eprintln!("  1 graph where later facts overturned a rule"),
            many => eprintln!("  {many} graphs where later facts overturned a rule"),
        }
        for (count, one, many) in [
            (counts.violations, "violation", "violations"),
            (counts.warnings, "warning", "warnings"),
            (counts.others, "note", "notes"),
        ] {
            match count {
                0 => {}
                1 => eprintln!("  1 {one} of a shape"),
                count => eprintln!("  {count} {many} of shapes"),
            }
        }
        if !self.args.quiet {
            let findings = &self.statistics.first_findings;
            // The first rule with a problem was explained already.
            let total = total - self.without_rules.min(1);
            summary.print(findings, first, total).await?;
        }
        Ok(())
    }
    /// Which rules and shapes the run used.
    fn print_use(&self) {
        let args = self.args;
        match &self.shacl.rules {
            RulesOutcome::Refused(refusal) => {
                eprintln!("no SHACL rule of the input was used: {refusal}");
            }
            RulesOutcome::Applied(applied) if !args.quiet => {
                match applied.count {
                    1 => eprintln!("1 SHACL rule applied"),
                    many => eprintln!("{many} SHACL rules applied"),
                }
                for one in &applied.unmade {
                    eprintln!("{}", one.message());
                }
            }
            RulesOutcome::Applied(..) | RulesOutcome::None => {}
        }
        match &self.shacl.shapes {
            ShapesOutcome::Refused(refusal) => {
                eprintln!("no shape of the input was used: {refusal}");
            }
            _ if args.quiet => {}
            ShapesOutcome::Checked(validated) => {
                let seen = match validated.seen {
                    Seen::Stated => "stated facts",
                    Seen::Program | Seen::Everything => "stated and inferred facts",
                };
                match validated.shapes {
                    0 if args.shapes.is_empty() => eprintln!("no shapes among the inputs"),
                    0 => eprintln!("the files of --shapes have no shapes"),
                    1 => eprintln!("1 shape checked against the {seen}"),
                    many => eprintln!("{many} shapes checked against the {seen}"),
                }
                for links in &validated.unfollowed {
                    eprintln!("<{}>: {}", links.property, links.message());
                }
                Ignored::summary(&validated.ignored)
                    .iter()
                    .for_each(|line| eprintln!("{line}"));
            }
            ShapesOutcome::None
                if !args.shapes.is_empty()
                    && !matches!(self.shacl.rules, RulesOutcome::Applied(..)) =>
            {
                eprintln!("the files of --shapes have no shapes");
            }
            ShapesOutcome::None if args.purpose == Purpose::Check => {
                eprintln!("no shapes among the inputs");
            }
            ShapesOutcome::None => {}
        }
    }
    /// Whether a check of this data fails: by `sh:conforms` if the user says what counts for it,
    /// and otherwise by a violation.
    pub fn fail_a_check(&self) -> bool {
        if self.args.conformance_disallows.is_some()
            && let Some(conforms) = self.described.conforms
        {
            return !conforms;
        }
        self.without_rules > 0 || self.statistics.findings.violations() || self.shacl.violations()
    }
}
