//! The complete RDFS closure of each graph, over the command's scratch storage.
use super::{
    args::Args, id::Id, profile::DatatypeName, source::Store, storage::EncodedTerm, terms::Terms,
};
use crate::{
    entailment::{
        NumericValueLimits, PropositionTypings, Rdf12SelectedMap, Rdfs12Closure,
        Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, Rdfs12ClosureReport,
        ValueModelLimits,
    },
    reasoning::{
        Inference, LiteralTypingLimits, OccurrenceLimits, Rdf12SourceDiagnostic,
        Rdf12SourceDiagnosticSink, Rdf12WitnessStore, ReasoningStore, RunLimits,
        SourceLiteralLimits,
    },
};
use rdf_reasoning::Rdf12ExistentialAxiomId;
use std::{
    collections::BTreeMap,
    io,
    num::{NonZeroU32, NonZeroU64},
};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;

/// Contradictions printed before the command gives up on listing them.
const MAXIMUM_WITNESSES: NonZeroU64 = NonZeroU64::new(100).unwrap();
/// Printed prefix of one term, whose whole text can take a mebibyte.
const PRINTED_CHARACTERS: usize = 200;

/// Closes graphs one at a time and sums their notes for the final statistics.
pub(super) struct Closures {
    closure: Rdfs12Closure,
    confined: u64,
    partial_propositions: bool,
}
impl Closures {
    pub fn new(args: &Args) -> anyhow::Result<Self> {
        // `max_steps` also bounds every storage operation of the whole command.
        let (steps, inferred) = (args.max_steps, args.max_inferred);
        let bytes = args.max_scratch_bytes.get();
        let config = Rdfs12ClosureConfig {
            axioms: inferred,
            structural: RunLimits::new(args.max_rounds, inferred, steps),
            // A triple term at the maximum input depth still has components.
            traversal: OccurrenceLimits::new(args.max_depth.saturating_add(1), steps, steps),
            inspection: SourceLiteralLimits::new(steps, MAXIMUM_WITNESSES, bytes),
            literals: LiteralTypingLimits::new(steps, inferred, bytes),
            iri_bytes: NonZeroU32::try_from(args.max_term_bytes).unwrap_or(NonZeroU32::MAX),
        };
        let map = Rdf12SelectedMap::new(
            DatatypeName::selection(&args.datatypes),
            NumericValueLimits::new(
                args.max_term_bytes
                    .get()
                    .min(XSD_NUMERIC_INTERPRETATION_MAX_BYTES),
                bytes,
            )?,
            steps,
            // The closure runs no value cases, so only the typing cap applies.
            ValueModelLimits::new(NonZeroU32::MIN, NonZeroU32::MIN, NonZeroU64::MIN, inferred),
        );
        Ok(Self {
            closure: Rdfs12Closure::new(config).with_selected(map),
            confined: 0,
            partial_propositions: false,
        })
    }

    /// Close one graph, or print why no interpretation satisfies it and fail.
    pub async fn run(&mut self, store: Store) -> anyhow::Result<()> {
        let terms = Terms {
            storage: store.storage.clone(),
            work: store.work.clone(),
        };
        let mut witnesses = Witnesses {
            terms: Terms {
                storage: store.storage.clone(),
                work: store.work.clone(),
            },
        };
        let graph = store.graph;
        let mut store = ClosureStore {
            store,
            blanks: BTreeMap::new(),
        };
        let outcome = self
            .closure
            .run(&mut store, &terms, &mut witnesses)
            .await
            .map_err(ClosureFailure)?;
        match outcome {
            Rdfs12ClosureOutcome::Closed(Rdfs12ClosureReport {
                confined,
                propositions,
                ..
            }) => {
                self.confined = self.confined.saturating_add(confined);
                self.partial_propositions |= propositions == PropositionTypings::Partial;
                Ok(())
            }
            Rdfs12ClosureOutcome::Inconsistent(_) => {
                let graph = match graph.name() {
                    None => "the default graph".to_owned(),
                    Some(name) => format!("graph {}", witnesses.text(name).await?),
                };
                anyhow::bail!("{graph} is inconsistent under the selected datatypes")
            }
        }
    }

    pub fn print_notes(&self) {
        eprintln!(
            "finite RDFS closure; not materialized: axioms of each rdf:_n absent from its graph, \
             triple terms as rdfs:Proposition (rdfs14)"
        );
        if self.confined > 0 {
            eprintln!(
                "{} resources have few possible datatype values; facts that hold only by \
                 checking each value are not included",
                self.confined
            );
        }
        if self.partial_propositions {
            eprintln!("a graph gives triple terms further RDFS consequences, which are omitted");
        }
    }
}

/// Keeps the library error as the source without requiring `Display` on terms.
#[derive(Debug)]
struct ClosureFailure(Rdfs12ClosureError<Id, io::Error>);
impl std::fmt::Display for ClosureFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for ClosureFailure {}

/// The command's store with this graph's blank witnesses.
struct ClosureStore {
    store: Store,
    // bounded: four standard requirements, one per selected datatype and one per
    // profile region of the finite catalogue.
    blanks: BTreeMap<Rdf12ExistentialAxiomId, Id>,
}
impl ReasoningStore for ClosureStore {
    type Term = Id;
    type Error = io::Error;
    type Snapshot = <Store as ReasoningStore>::Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<Id> {
        self.store.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Self::Snapshot> {
        self.store.snapshot().await
    }
    async fn contains(&mut self, triple: &[Id; 3]) -> io::Result<bool> {
        self.store.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<Id>) -> io::Result<bool> {
        self.store.insert_inferred(inference).await
    }
    async fn stage(&mut self, inference: Inference<Id>) -> io::Result<u64> {
        self.store.stage(inference).await
    }
    async fn settle(&mut self) -> io::Result<u64> {
        self.store.settle().await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}
impl Rdf12WitnessStore for ClosureStore {
    async fn resolve_existential_blank(&mut self, id: Rdf12ExistentialAxiomId) -> io::Result<Id> {
        if let Some(blank) = self.blanks.get(&id) {
            return Ok(*blank);
        }
        self.store.work.step()?;
        // Every input label starts with `input`, so these labels are fresh.
        let graph = self.store.graph.name().map_or(0, Id::ordinal);
        let label = format!("rdfs{graph}_{}", self.blanks.len());
        let blank = oxrdf::BlankNode::new(label).map_err(io::Error::other)?;
        let term = EncodedTerm::new(&blank.into(), usize::MAX)?;
        let blank = self.store.storage.resolve(term).await?;
        self.blanks.insert(id, blank);
        Ok(blank)
    }
}

/// Prints each contradiction to stderr as it is found.
struct Witnesses {
    terms: Terms,
}
impl Witnesses {
    async fn text(&self, term: Id) -> io::Result<String> {
        let text = self.terms.storage.text(term).await?;
        Ok(match text.char_indices().nth(PRINTED_CHARACTERS) {
            Some((end, _)) => format!("{}...", &text[..end]),
            None => text,
        })
    }
    async fn describe(&self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<String> {
        use Rdf12SourceDiagnostic as D;
        Ok(match diagnostic {
            D::IllTypedLiteral { occurrence, .. }
            | D::SelectedIllTypedLiteral { occurrence, .. } => {
                format!("ill-typed literal {}", self.text(occurrence.literal).await?)
            }
            D::DatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::SelectedDatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::EmptyValueIntersection { member, datatypes } => {
                // bounded: the finite datatype catalogue.
                let names: Vec<_> = datatypes.iter().map(|d| format!("<{}>", d.iri())).collect();
                format!(
                    "{} is in datatypes without a common value: {}",
                    self.text(member).await?,
                    names.join(", ")
                )
            }
            D::DatatypeAsValue { member, datatype } => format!(
                "the datatype {} is typed as a value of <{}>",
                self.text(member).await?,
                datatype.iri()
            ),
            D::LiteralOutsideDatatype { literal, datatype } => format!(
                "{} is typed by <{}>, which does not contain its value",
                self.text(literal).await?,
                datatype.iri()
            ),
            D::FalseDatatypeInclusion { subset, superset } => format!(
                "<{}> is stated to be a subclass of <{}>, which lacks some of its values",
                subset.iri(),
                superset.iri()
            ),
        })
    }
}
impl Rdf12SourceDiagnosticSink for Witnesses {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<()> {
        eprintln!("inconsistent: {}", self.describe(diagnostic).await?);
        Ok(())
    }
}
