//! What the store needs to know of a run.
use super::{
    choice::{Emit, SameAs},
    store::TermLimits,
};
use crate::reasoning::RuleSelection;
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet};
use std::{num::NonZeroUsize, path::PathBuf, time::SystemTime};

/// Where a run puts what memory has no room for.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ScratchFiles {
    /// The temporary folder of the system. Without a usable one, everything stays in memory.
    #[default]
    System,
    /// This folder. It must exist.
    In(PathBuf),
    /// Nowhere: the run ends with a limit when its memory is full.
    Forbidden,
}

pub(crate) struct Settings {
    /// Bytes of memory. Without it they follow from the machine or the container.
    pub memory: Option<u64>,
    /// Threads that reason. Without it they follow from the machine and the memory.
    pub workers: Option<NonZeroUsize>,
    pub scratch: ScratchFiles,
    pub max_scratch_bytes: u64,
    /// Inferred facts of all graphs together.
    pub max_inferred: u64,
    /// Work steps of all graphs together.
    pub max_steps: u64,
    pub terms: TermLimits,
    pub emit: Emit,
    /// How the output has equal terms. `None` if no rule makes terms equal.
    pub same_as: Option<SameAs>,
    pub numeric_identity: NumericIdentityPolicy,
    /// The datatypes whose literals have a value.
    pub datatypes: RdfMappedDatatypeSet,
    /// The rules of a run that reports problems.
    pub checked: Option<RuleSelection>,
    /// Whether inferred triples that hold in every graph are left out.
    pub hides_axioms: bool,
    /// Whether a malformed list ends the run.
    pub strict: bool,
    /// What `NOW()` is.
    pub now: SystemTime,
}
#[cfg(test)]
impl Default for Settings {
    /// All rules of OWL 2 RL, as the command runs them.
    fn default() -> Self {
        use rdf_reasoning::RdfSelectedDatatype;
        const TERM: NonZeroUsize = NonZeroUsize::new(1 << 20).unwrap();
        Self {
            memory: None,
            workers: None,
            scratch: ScratchFiles::System,
            max_scratch_bytes: u64::MAX,
            max_inferred: u64::MAX,
            max_steps: u64::MAX,
            terms: TermLimits {
                text: TERM.get(),
                value: TERM,
            },
            emit: Emit::All,
            same_as: Some(SameAs::Linked),
            numeric_identity: NumericIdentityPolicy::XsdValueSpaces,
            datatypes: RdfMappedDatatypeSet::with_defaults(RdfSelectedDatatype::ALL),
            checked: Some(RuleSelection::owl2_rl()),
            hides_axioms: true,
            strict: false,
            now: SystemTime::now(),
        }
    }
}
