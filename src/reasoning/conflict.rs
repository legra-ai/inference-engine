use super::literal_selection::LiteralRuleSelection;
use super::{
    LiteralRole, ReasoningError, ReasoningStore, RuleProgram,
    join::{Joins, Matches},
    program::{Bindings, Rule, Signature},
};
use datalog_structural_model as datalog;
use rdf_reasoning::{Rdf12DatatypeConflictId, RdfSelectedDatatypeConflictId};
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt, future::Future, num::NonZeroU64};

/// Non-RDF evidence that one exact member belongs to two disjoint default types.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatatypeConflict<T> {
    /// Shared diagnostic identity; this is not a W3C entailment-rule name.
    pub id: Rdf12DatatypeConflictId,
    /// Exact caller-owned member key; no lexical/value identity is guessed.
    pub member: T,
    /// Both positive type premises in shared definition order.
    pub premises: [[T; 3]; 2],
}

/// Caller-owned asynchronous diagnostics storage, separate from RDF scratch.
pub trait DatatypeConflictSink: Send {
    /// Exact source term identity.
    type Term: Clone + Eq + Send + Sync;
    /// Backend failure; errors abort the attempt rather than lose diagnostics.
    type Error: Error + Send + Sync + 'static;
    /// Retain one witness with this attempt's immutable source scope and snapshot.
    /// Stream/spill records and discard partial output if the check fails.
    fn record(
        &mut self,
        conflict: DatatypeConflict<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Strict caps on examined rows and emitted diagnostic records.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatatypeConflictLimits {
    diagnostics: NonZeroU64,
    matches: NonZeroU64,
}
impl DatatypeConflictLimits {
    /// Set diagnostic output and total cursor-row limits independently.
    pub const fn new(diagnostics: NonZeroU64, matches: NonZeroU64) -> Self {
        Self {
            diagnostics,
            matches,
        }
    }
}

/// Completed counters for the selected fixed checks; not a consistency verdict.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatatypeConflictReport {
    /// Examined rows, including repeated indexed probes across pairs.
    pub matches: u64,
    /// Recorded supported conflicts. Zero does not certify RDF/RDFS consistency.
    pub diagnostics: u64,
}

/// Failure to finish the entire selected source diagnostic phase.
#[derive(Debug)]
#[non_exhaustive]
pub enum DatatypeConflictError<E> {
    /// Target augmentation must never participate in source consistency checks.
    WrongRole,
    /// Bounded diagnostic storage was exhausted; partial records are unpublished.
    DiagnosticsLimitExceeded,
    /// Compilation, backend, cancellation or cursor-work failure.
    Execution(ReasoningError<E>),
}
impl<E> From<ReasoningError<E>> for DatatypeConflictError<E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Execution(error)
    }
}
impl<E: fmt::Display> fmt::Display for DatatypeConflictError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongRole => {
                f.write_str("datatype conflict checking requires source-only context")
            }
            Self::DiagnosticsLimitExceeded => {
                f.write_str("datatype conflict diagnostic limit exceeded")
            }
            Self::Execution(error) => error.fmt(f),
        }
    }
}
impl<E: Error + 'static> Error for DatatypeConflictError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Execution(error) => Some(error),
            _ => None,
        }
    }
}

/// Execute shared default-map conflict clauses against one source-only closure.
///
/// The controller must first validate source literals and close source facts,
/// including nonempty datatype witnesses, and must not add target context yet.
/// The role guard rejects explicit target input; it cannot audit a caller's
/// snapshot selection or certify completion of the preceding semantic phases.
/// This operation does not assert negative membership or write RDF facts.
pub struct Rdf12DatatypeConflictChecker {
    limits: DatatypeConflictLimits,
}
impl Rdf12DatatypeConflictChecker {
    /// Configure strict work and diagnostic limits.
    pub const fn new(limits: DatatypeConflictLimits) -> Self {
        Self { limits }
    }

    /// Stream all detected witnesses from one immutable selected source snapshot.
    ///
    /// One fixed shared clause, and per premise a bounded number of cursors and
    /// matches, are retained. The sink
    /// owns scope/snapshot provenance and durable/spilled storage. An empty
    /// successful report only excludes these three witnessed default-map clashes
    /// in the supplied closure; it does not prove overall consistency.
    ///
    /// # Errors
    /// Wrong role, storage, cancellation and exhausted budgets abort the attempt.
    /// A late cursor failure must invalidate any already staged diagnostics.
    pub async fn run<S, D>(
        &self,
        store: &mut S,
        role: LiteralRole,
        sink: &mut D,
    ) -> Result<DatatypeConflictReport, DatatypeConflictError<S::Error>>
    where
        S: ReasoningStore,
        D: DatatypeConflictSink<Term = S::Term, Error = S::Error>,
    {
        let mut check = Check::begin(store, role, self.limits).await?;
        for &id in Rdf12DatatypeConflictId::ALL {
            let (rule, relation) = (id.definition(), id.witness_relation());
            let records = DefaultConflicts { id, sink };
            check.rule(store, rule, relation, records).await?;
        }
        check.finish(store)
    }
    fn cancel<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// One exact member and both positive premises witnessing a selected contradiction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumericDatatypeConflict<T> {
    /// Exact selected shared definition parameters.
    pub id: RdfSelectedDatatypeConflictId,
    /// Exact member key; no RDF term identity is rewritten.
    pub member: T,
    /// Numeric and default type premises, in shared definition order.
    pub premises: [[T; 3]; 2],
}
/// Stream selected numeric diagnostics into caller-owned bounded/spilled storage.
pub trait NumericDatatypeConflictSink: Send {
    /// Exact source term key.
    type Term: Clone + Eq + Send + Sync;
    /// Storage failure aborts the attempt.
    type Error: Error + Send + Sync + 'static;
    /// Retain the witness with the selected graph/snapshot and implementation identity.
    fn record(
        &mut self,
        conflict: NumericDatatypeConflict<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
/// Execute optional numeric/default disjointness clauses over a completed source closure.
/// Zero supported diagnostics is not a source consistency verdict.
pub struct NumericDatatypeConflictChecker {
    selected: LiteralRuleSelection,
    limits: DatatypeConflictLimits,
}
impl NumericDatatypeConflictChecker {
    /// Select shared numeric keys and strict cumulative limits.
    pub fn new(selected: impl Into<LiteralRuleSelection>, limits: DatatypeConflictLimits) -> Self {
        Self {
            selected: selected.into(),
            limits,
        }
    }
    /// Inspect only the supplied immutable source closure, before target augmentation.
    /// One fixed two-premise clause and its indexed join are retained.
    /// All chosen clauses must reach EOF; late read, cancellation and budget errors
    /// invalidate every pending diagnostic. The sink owns attempt provenance and
    /// promotion policy. Integer/decimal overlap is never classified as disjointness;
    /// float, double and decimal value spaces are pairwise disjoint.
    pub async fn run<S, D>(
        &self,
        store: &mut S,
        role: LiteralRole,
        sink: &mut D,
    ) -> Result<DatatypeConflictReport, DatatypeConflictError<S::Error>>
    where
        S: ReasoningStore,
        D: NumericDatatypeConflictSink<Term = S::Term, Error = S::Error>,
    {
        let mut check = Check::begin(store, role, self.limits).await?;
        for id in self.selected.conflicts() {
            let (rule, relation) = (id.definition(), id.witness_relation());
            let records = SelectedConflicts { id, sink };
            check.rule(store, rule, &relation, records).await?;
        }
        check.finish(store)
    }
}

/// Stores what one rule reports about a member, with both of its types.
trait Records<S: ReasoningStore>: Send {
    fn record(
        &mut self,
        member: S::Term,
        premises: [[S::Term; 3]; 2],
    ) -> impl Future<Output = Result<(), S::Error>> + Send;
}
struct DefaultConflicts<'a, D> {
    id: Rdf12DatatypeConflictId,
    sink: &'a mut D,
}
impl<S, D> Records<S> for DefaultConflicts<'_, D>
where
    S: ReasoningStore,
    D: DatatypeConflictSink<Term = S::Term, Error = S::Error>,
{
    async fn record(
        &mut self,
        member: S::Term,
        premises: [[S::Term; 3]; 2],
    ) -> Result<(), S::Error> {
        let conflict = DatatypeConflict {
            id: self.id,
            member,
            premises,
        };
        self.sink.record(conflict).await
    }
}
struct SelectedConflicts<'a, D> {
    id: RdfSelectedDatatypeConflictId,
    sink: &'a mut D,
}
impl<S, D> Records<S> for SelectedConflicts<'_, D>
where
    S: ReasoningStore,
    D: NumericDatatypeConflictSink<Term = S::Term, Error = S::Error>,
{
    async fn record(
        &mut self,
        member: S::Term,
        premises: [[S::Term; 3]; 2],
    ) -> Result<(), S::Error> {
        let conflict = NumericDatatypeConflict {
            id: self.id,
            member,
            premises,
        };
        self.sink.record(conflict).await
    }
}

/// One check of a source snapshot by several rules, within common limits.
struct Check<P> {
    source: P,
    limits: DatatypeConflictLimits,
    report: DatatypeConflictReport,
}
impl<P> Check<P> {
    async fn begin<S: ReasoningStore<Snapshot = P>>(
        store: &mut S,
        role: LiteralRole,
        limits: DatatypeConflictLimits,
    ) -> Result<Self, DatatypeConflictError<S::Error>> {
        if role != LiteralRole::Source {
            return Err(DatatypeConflictError::WrongRole);
        }
        Rdf12DatatypeConflictChecker::cancel(store)?;
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        Ok(Self {
            source,
            limits,
            report: DatatypeConflictReport::default(),
        })
    }
    /// Record every match of one rule.
    async fn rule<S: ReasoningStore<Snapshot = P>, R: Records<S>>(
        &mut self,
        store: &mut S,
        rule: datalog::Rule,
        relation: &str,
        records: R,
    ) -> Result<(), DatatypeConflictError<S::Error>> {
        let program = RuleProgram::native(vec![rule], &Signature::diagnostic(relation));
        let program = program.map_err(ReasoningError::from)?;
        let mut witnesses = Witnesses {
            records,
            maximum: self.limits.diagnostics,
            diagnostics: &mut self.report.diagnostics,
        };
        let mut joins = Joins {
            store,
            matches: &mut witnesses,
            examined: &mut self.report.matches,
            limit: self.limits.matches,
        };
        for rule in program.resolve(joins.store).await?.into_rules() {
            joins.apply(&rule, &self.source).await?;
        }
        Ok(())
    }
    fn finish<S: ReasoningStore<Snapshot = P>>(
        self,
        store: &S,
    ) -> Result<DatatypeConflictReport, DatatypeConflictError<S::Error>> {
        Rdf12DatatypeConflictChecker::cancel(store)?;
        Ok(self.report)
    }
}

/// Counts and records the matches of one rule.
struct Witnesses<'a, R> {
    records: R,
    maximum: NonZeroU64,
    diagnostics: &'a mut u64,
}
impl<S: ReasoningStore, R: Records<S>> Matches<S> for Witnesses<'_, R> {
    type Error = DatatypeConflictError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        Rdf12DatatypeConflictChecker::cancel(store)?;
        if *self.diagnostics == self.maximum.get() {
            return Err(DatatypeConflictError::DiagnosticsLimitExceeded);
        }
        let [member] = rule.head.ground(&bindings);
        let premises = rule.fixed_evidence(&bindings);
        let recorded = self.records.record(member, premises).await;
        recorded.map_err(ReasoningError::Storage)?;
        Rdf12DatatypeConflictChecker::cancel(store)?;
        *self.diagnostics += 1;
        Ok(())
    }
}
