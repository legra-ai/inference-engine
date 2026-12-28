//! Which results make data not conform (`sh:conformanceDisallows`, ADR 0028).
use shacl_structural_model::Severity;
use std::{collections::BTreeSet, error::Error, fmt, str::FromStr};

/// The severities whose results make `sh:conforms` false.
///
/// The default is that of SHACL 1.2: `sh:Violation`, `sh:Warning` and `sh:Info`. With
/// [`Self::every`] each result counts, as in SHACL 1.0. The set is for the whole validation, also
/// for the shapes that others refer to and for the conditions of rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DisallowedSeverities(Members);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Members {
    Every,
    // bounded: as many as the caller names.
    These(BTreeSet<Severity>),
}
impl DisallowedSeverities {
    const DEFAULT: [Severity; 3] = [Severity::Violation, Severity::Warning, Severity::Info];
    /// Those that SHACL has a name for.
    const NAMED: [Severity; 5] = [
        Severity::Violation,
        Severity::Warning,
        Severity::Info,
        Severity::Debug,
        Severity::Trace,
    ];

    /// Every severity, also those that only a shapes graph knows. Data without any result is all
    /// that conforms, as in SHACL 1.0.
    #[must_use]
    pub const fn every() -> Self {
        Self(Members::Every)
    }
    /// Whether a result with this severity makes data not conform.
    #[must_use]
    pub fn has(&self, severity: &Severity) -> bool {
        match &self.0 {
            Members::Every => true,
            Members::These(severities) => severities.contains(severity),
        }
    }
}
impl Default for DisallowedSeverities {
    fn default() -> Self {
        Self(Members::These(Self::DEFAULT.into()))
    }
}
/// Without any severity it is the default set, as SHACL has no way to state an empty one.
impl FromIterator<Severity> for DisallowedSeverities {
    fn from_iter<T: IntoIterator<Item = Severity>>(severities: T) -> Self {
        let severities: BTreeSet<_> = severities.into_iter().collect();
        match severities.is_empty() {
            true => Self::default(),
            false => Self(Members::These(severities)),
        }
    }
}
impl<const N: usize> From<[Severity; N]> for DisallowedSeverities {
    fn from(severities: [Severity; N]) -> Self {
        severities.into_iter().collect()
    }
}
/// Reads names such as `violation`, and IRIs of other severities, with commas in between. The
/// name `any` stands for every severity.
impl FromStr for DisallowedSeverities {
    type Err = UnknownSeverity;

    fn from_str(text: &str) -> Result<Self, UnknownSeverity> {
        if text == "any" {
            return Ok(Self::every());
        }
        let severity = |name: &str| {
            Ok(match name {
                "violation" => Severity::Violation,
                "warning" => Severity::Warning,
                "info" => Severity::Info,
                "debug" => Severity::Debug,
                "trace" => Severity::Trace,
                iri if iri.contains(':') => {
                    Severity::from_iri(iri).map_err(|_| UnknownSeverity(iri.to_owned()))?
                }
                other => return Err(UnknownSeverity(other.to_owned())),
            })
        };
        text.split(',').map(severity).collect()
    }
}
/// A text that names no severity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnknownSeverity(String);
impl fmt::Display for UnknownSeverity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is no severity; use violation, warning, info, debug, trace or an IRI, or any \
             alone for all of them",
            self.0
        )
    }
}
impl Error for UnknownSeverity {}

/// Whether data conforms, result by result.
#[derive(Clone, Debug)]
pub(crate) struct Verdict {
    disallowed: DisallowedSeverities,
    /// The severities without a name in SHACL that results had, if each counts.
    // bounded: by the severities of the shapes graph.
    others: BTreeSet<Severity>,
    conforms: bool,
}
impl Verdict {
    pub const fn new(disallowed: DisallowedSeverities) -> Self {
        Self {
            disallowed,
            others: BTreeSet::new(),
            conforms: true,
        }
    }
    /// Count a result.
    pub fn add(&mut self, severity: &Severity) {
        if !self.disallowed.has(severity) {
            return;
        }
        self.conforms = false;
        let is_other = matches!(severity, Severity::Custom(_));
        if is_other && self.disallowed.0 == Members::Every && !self.others.contains(severity) {
            self.others.insert(severity.clone());
        }
    }
    /// Whether a result with this severity makes data not conform.
    pub fn disallows(&self, severity: &Severity) -> bool {
        self.disallowed.has(severity)
    }
    pub const fn conforms(&self) -> bool {
        self.conforms
    }
    /// What a report has to say about the set: nothing for that of SHACL. If every severity
    /// counts, these are the ones with a name and those of the results.
    pub fn stated(&self) -> impl Iterator<Item = &Severity> {
        let is_default = self.disallowed == DisallowedSeverities::default();
        let (named, these) = match &self.disallowed.0 {
            Members::Every => (&DisallowedSeverities::NAMED[..], None),
            Members::These(severities) => (&[][..], (!is_default).then_some(severities)),
        };
        named
            .iter()
            .chain(&self.others)
            .chain(these.into_iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::{DisallowedSeverities, Severity, Verdict};

    fn own() -> Severity {
        Severity::from_iri("urn:own").unwrap()
    }
    fn set(text: &str) -> DisallowedSeverities {
        text.parse().unwrap()
    }
    #[test]
    fn the_default_is_that_of_shacl() {
        let default = DisallowedSeverities::default();
        assert_eq!(default, set("info,violation,warning"));
        assert_eq!(default, DisallowedSeverities::from([]));
        for (severity, counts) in [
            (Severity::Violation, true),
            (Severity::Info, true),
            (Severity::Debug, false),
            (own(), false),
        ] {
            assert_eq!(default.has(&severity), counts, "{severity:?}");
            assert!(DisallowedSeverities::every().has(&severity));
        }
        assert!(set("debug,urn:own").has(&own()));
    }
    #[test]
    fn a_name_that_is_none_is_an_error() {
        for text in ["", "high", "violation,", "Violation", "any,info", "a b:c"] {
            assert!(text.parse::<DisallowedSeverities>().is_err(), "{text:?}");
        }
    }
    #[test]
    fn a_report_states_every_set_but_the_default() {
        let stated = |set: DisallowedSeverities| {
            let mut verdict = Verdict::new(set);
            verdict.add(&Severity::Debug);
            verdict.add(&own());
            let stated: Vec<_> = verdict
                .stated()
                .map(|one| one.as_str().to_owned())
                .collect();
            (stated.join(" "), verdict.conforms())
        };
        assert_eq!(stated(set("info,violation,warning")), (String::new(), true));
        assert_eq!(stated(set("violation")), ("Violation".into(), true));
        let all = "Violation Warning Info Debug Trace urn:own";
        assert_eq!(stated(set("any")), (all.into(), false));
    }
}
