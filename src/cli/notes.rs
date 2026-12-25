//! What the command says on stderr about how it reasoned.
use super::args::Args;
use crate::engine::{Announce, ClosureNotes, Limit};

/// Tells what ends a strict run.
pub(super) struct Stderr;
impl Announce for Stderr {
    fn contradiction(&self, description: &str) {
        eprintln!("inconsistent: {description}");
    }
    fn others(&self) {
        eprintln!("there are more contradictions; without --strict all are reported");
    }
}

/// Which options help against what ended the run, as the end of its message.
pub(super) fn remedy(error: &anyhow::Error) -> &'static str {
    match Limit::behind(error.as_ref()) {
        Some(Limit::Memory) => "; raise --max-memory or give a --scratch-dir",
        _ => "",
    }
}

impl Args {
    /// Say which rules ran, and what is not in the result.
    pub fn print_notes(&self, closure: Option<ClosureNotes>) {
        let rules = self.rules();
        let Some(closure) = closure else {
            if !rules.is_empty() {
                let (name, summary) = (rules.name(), rules.selection().summary());
                eprintln!("{name}: {summary}; no axioms or datatypes");
            }
            return;
        };
        if let Some(standard) = rules.standard() {
            eprintln!("{standard}");
        }
        eprintln!(
            "finite RDFS closure; not materialized: axioms of each rdf:_n absent from its graph, \
             triple terms as rdfs:Proposition (rdfs14)"
        );
        if closure.confined > 0 {
            eprintln!(
                "{} resources have few possible datatype values; facts that hold only by \
                 checking each value are not included",
                closure.confined
            );
        }
        if closure.partial_propositions {
            eprintln!("a graph gives triple terms further RDFS consequences, which are omitted");
        }
    }
}
