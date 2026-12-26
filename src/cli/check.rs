//! `inference-engine check`: a run that finds the same problems and writes no facts.
use super::args::{Args, Emit};
use clap::{
    ArgMatches, Command, CommandFactory, FromArgMatches,
    error::{Error, ErrorKind},
    parser::ValueSource,
};
use std::ffi::OsString;

/// What a command line asks for.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Purpose {
    /// Write facts, and what is wrong with the data.
    #[default]
    Infer,
    /// Only answer whether something is wrong with the data.
    Check,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    /// The run is complete.
    Complete {
        /// Whether the data has a violation.
        violations: bool,
        /// Whether a graph has no conclusions of the rules that the user gave.
        without_rules: bool,
    },
    Failed,
    /// The shapes files cannot be used, so that nothing ran.
    Refused,
}
impl Purpose {
    const CHECK: &'static str = "check";

    /// The purpose that the first argument names, and the other arguments.
    pub fn of(mut args: Vec<OsString>) -> (Self, Vec<OsString>) {
        if args.first().is_some_and(|name| name == Self::CHECK) {
            args.remove(0);
            (Self::Check, args)
        } else {
            (Self::Infer, args)
        }
    }
    /// Read the arguments that follow the name of the command.
    pub fn parse(self, args: Vec<OsString>) -> Result<Args, Error> {
        let mut command = self.command();
        let line = std::iter::once(OsString::from(command.get_name())).chain(args);
        let matches = command.try_get_matches_from_mut(line)?;
        let mut args =
            Args::from_arg_matches(&matches).map_err(|error| error.format(&mut command))?;
        if self == Self::Check {
            Refused::check(&matches).map_err(|(kind, reason)| command.error(kind, reason))?;
            args.purpose = self;
            args.emit = Emit::Nothing;
        }
        Ok(args)
    }
    fn command(self) -> Command {
        let command = Args::command();
        if self == Self::Infer {
            return command;
        }
        let command = command
            .name("inference-engine check")
            .bin_name("inference-engine check")
            .about("Report what is wrong with RDF data, without writing facts.")
            .after_help(
                "The run is the same as without \"check\", with the same rules and the same findings,
because many contradictions only show after inference. The output has the validation
report and metadata about the run, but no facts. The first problems are on stderr.
SHACL shapes among the inputs, or in the files of --shapes, are used too.

Exit status: 0 if there is no violation, 1 if there is one, and 2 if the check could not
run or finish. A warning, such as a literal too large to check, is no violation.",
            );
        Refused::ALL.iter().fold(command, |command, refused| {
            command.mut_arg(refused.id, |option| option.hide(true))
        })
    }
    /// The exit status of a run.
    pub const fn status(self, outcome: Outcome) -> u8 {
        match (self, outcome) {
            (
                _,
                Outcome::Complete {
                    without_rules: true,
                    ..
                },
            )
            | (
                Self::Check,
                Outcome::Complete {
                    violations: true, ..
                },
            )
            | (Self::Infer, Outcome::Failed) => 1,
            (_, Outcome::Complete { .. }) => 0,
            (Self::Check, Outcome::Failed) | (_, Outcome::Refused) => 2,
        }
    }
}

/// An option that has no meaning for a check.
struct Refused {
    id: &'static str,
    option: &'static str,
    reason: &'static str,
}
type Refusal = (ErrorKind, String);
impl Refused {
    const FACTS: &'static str = "it selects or shapes facts, and a check writes none";
    const REPORT: &'static str = "the report is what a check is for";
    const ALL: [Self; 6] = [
        Self::new("emit", "--emit", Self::FACTS),
        Self::new("same_as", "--same-as", Self::FACTS),
        Self::new("include_axioms", "--include-axioms", Self::FACTS),
        Self::new("no_quality", "--no-quality", Self::REPORT),
        Self::new("no_metadata", "--no-metadata", Self::REPORT),
        Self::new(
            "strict",
            "--strict",
            "a check already fails on a violation, with a report of all of them",
        ),
    ];

    const fn new(id: &'static str, option: &'static str, reason: &'static str) -> Self {
        Self { id, option, reason }
    }
    fn check(matches: &ArgMatches) -> Result<(), Refusal> {
        let used =
            |refused: &&Self| matches.value_source(refused.id) == Some(ValueSource::CommandLine);
        Self::ALL.iter().find(used).map_or(Ok(()), |refused| {
            let Self { option, reason, .. } = refused;
            let reason = format!("check does not take {option}: {reason}");
            Err((ErrorKind::ArgumentConflict, reason))
        })
    }
}
