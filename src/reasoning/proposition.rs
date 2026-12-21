use super::{
    Evidence, Inference, Limit, Rdf12TripleTermStore, ReasoningError, ReasoningStore, RuleProgram,
    TripleCursor, TripleSource,
    join::{Joins, Matches},
    program::{Bindings, Rule, Signature},
};
use rdf_reasoning::Rdf12PropositionRuleId;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

/// Work and output budgets for one finite Grdfs14 constructor phase.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropositionLimits {
    inferred: NonZeroU64,
    matches: NonZeroU64,
}
impl PropositionLimits {
    /// Bound novel output tuples and examined rows in the selected constructor mode.
    pub const fn new(inferred: NonZeroU64, matches: NonZeroU64) -> Self {
        Self { inferred, matches }
    }
}

/// Completed counters for one constructor phase, not a recursive fixpoint claim.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropositionReport {
    /// Examined join rows, or candidate plus exact-premise rows in targeted execution.
    pub matches: u64,
    /// Novel proposition-membership tuples, excluding asserted/inferred duplicates.
    pub inferred: u64,
}

/// The rule that makes propositions.
const CONSTRUCTOR: Rdf12PropositionRuleId = Rdf12PropositionRuleId::Grdfs14;

/// Execute shared Grdfs14 once over an immutable, explicitly selected snapshot.
///
/// The controller supplies adequate typing and source/target/substitution context
/// before construction. This operation does not certify a complete schedule for
/// the draft standard's postulated Appendix A entailment procedure. Newly created
/// terms must never feed an unrestricted recursive construction loop.
pub struct Rdf12PropositionConstructor {
    limits: PropositionLimits,
}
impl Rdf12PropositionConstructor {
    /// Set strict work/output caps; the backend separately caps dictionary/nesting.
    pub const fn new(limits: PropositionLimits) -> Self {
        Self { limits }
    }

    /// Construct generalized triple terms from three shared typing premises.
    ///
    /// Exactly one snapshot, and per premise a bounded number of cursors and matches,
    /// are retained. There
    /// is no graph collection or recursive constructor feedback. Preserve this
    /// phase's snapshot, scope and origins alongside the retained rule/premises.
    /// Contents of constructed terms are never asserted into the graph.
    ///
    /// # Errors
    /// Compilation, storage, substituted-term construction, cancellation and
    /// budget errors abort the entire attempt; discard all partial staged output.
    pub async fn run<S: Rdf12TripleTermStore>(
        &self,
        store: &mut S,
    ) -> Result<PropositionReport, ReasoningError<S::Error>> {
        Self::cancel(store)?;
        let rule = Self::rule(store).await?;
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let mut constructed = Constructed::new(self.limits.inferred);
        let mut matches = 0;
        let mut joins = Joins {
            store,
            matches: &mut constructed,
            examined: &mut matches,
            limit: self.limits.matches,
        };
        joins.apply(&rule, &source).await?;
        let report = PropositionReport {
            matches,
            inferred: constructed.inferred,
        };
        Self::cancel(store)?;
        Ok(report)
    }
    /// Construct only caller-selected subject/predicate/object candidates.
    ///
    /// Candidates are structural tuples, not asserted RDF premises. The controller
    /// streams existing terms or adequately substituted target goals; it remains
    /// responsible for selection completeness and source/target phase ordering.
    /// One immutable snapshot verifies all three exact shared typing premises.
    /// No resource/property Cartesian product or recursive feedback is generated.
    /// Missing premises skip a candidate, not establish non-entailment.
    ///
    /// `matches` counts candidate rows plus examined premise rows. Both empty and
    /// successful premise probes are exhausted, so late backend errors invalidate
    /// prior staging. All ordinary constructor output/depth/cancellation errors
    /// retain their abort semantics. The candidate cursor must be bounded/streamed.
    ///
    /// # Errors
    /// Read/compile/storage, malformed probes, cancellation and budgets fail the
    /// entire attempt; discard all partial staged output and dictionary additions.
    pub async fn run_candidates<S, C>(
        &self,
        store: &mut S,
        candidates: &mut C,
    ) -> Result<PropositionReport, ReasoningError<S::Error>>
    where
        S: Rdf12TripleTermStore,
        C: TripleCursor<Term = S::Term, Error = S::Error>,
    {
        let mut phase = self.begin(store).await?;
        while let Some(candidate) = self.next(candidates, store, &mut phase.report).await? {
            phase.candidate(store, candidate).await?;
        }
        Self::cancel(store)?;
        Ok(phase.report)
    }
    pub(super) async fn begin<S: Rdf12TripleTermStore>(
        &self,
        store: &mut S,
    ) -> Result<PropositionPhase<S::Snapshot>, ReasoningError<S::Error>> {
        Self::cancel(store)?;
        let rule = Self::rule(store).await?;
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        Ok(PropositionPhase {
            constructor: Self::new(self.limits),
            rule,
            source,
            report: PropositionReport::default(),
        })
    }
    async fn rule<S: ReasoningStore>(
        store: &mut S,
    ) -> Result<Rule<S::Term>, ReasoningError<S::Error>> {
        let definition = vec![CONSTRUCTOR.definition()];
        let program = RuleProgram::native(definition, &Signature::PROPOSITIONS)?;
        let program = program.resolve(store).await?;
        let rule = program.into_rules().next();
        Ok(rule.expect("a program with one definition has one rule"))
    }
    async fn next<S: ReasoningStore, C: TripleCursor<Term = S::Term, Error = S::Error>>(
        &self,
        cursor: &mut C,
        store: &mut S,
        report: &mut PropositionReport,
    ) -> Result<Option<[S::Term; 3]>, ReasoningError<S::Error>> {
        Self::cancel(store)?;
        let row = cursor.next().await.map_err(ReasoningError::Storage)?;
        if row.is_some() {
            self.charge(store, report).await?;
        }
        Ok(row)
    }
    async fn charge<S: ReasoningStore>(
        &self,
        store: &mut S,
        report: &mut PropositionReport,
    ) -> Result<(), ReasoningError<S::Error>> {
        Self::cancel(store)?;
        if report.matches == self.limits.matches.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        report.matches += 1;
        crate::cooperative::checkpoint(report.matches).await;
        Self::cancel(store)
    }
    fn cancel<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Makes a proposition of each match, and counts the new ones against their cap.
struct Constructed {
    maximum: NonZeroU64,
    inferred: u64,
}
impl Constructed {
    const fn new(maximum: NonZeroU64) -> Self {
        Self {
            maximum,
            inferred: 0,
        }
    }
}
impl<S: Rdf12TripleTermStore> Matches<S> for Constructed {
    type Error = ReasoningError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        mut bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        Rdf12PropositionConstructor::cancel(store)?;
        for creation in &rule.creations {
            let term = store.resolve_triple_term(creation.triple.ground(&bindings));
            let term = term.await.map_err(ReasoningError::Storage)?;
            bindings[creation.variable] = Some(term);
        }
        let triple = rule.head.ground(&bindings);
        let known = store.contains(&triple).await;
        if known.map_err(ReasoningError::Storage)? {
            return Ok(());
        }
        Rdf12PropositionConstructor::cancel(store)?;
        if self.inferred == self.maximum.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Inferred));
        }
        let evidence = Evidence::Proposition {
            rule: CONSTRUCTOR,
            premises: rule.fixed_evidence(&bindings),
        };
        let novel = store.insert_inferred(Inference { triple, evidence }).await;
        self.inferred += u64::from(novel.map_err(ReasoningError::Storage)?);
        Ok(())
    }
}

/// A single fixed-premise-snapshot phase shared by manual and automatic selection.
pub(super) struct PropositionPhase<P: TripleSource> {
    constructor: Rdf12PropositionConstructor,
    rule: Rule<P::Term>,
    source: P,
    pub(super) report: PropositionReport,
}
impl<P: TripleSource> PropositionPhase<P> {
    pub(super) fn source(&self) -> &P {
        &self.source
    }
    pub(super) async fn candidate<S>(
        &mut self,
        store: &mut S,
        candidate: [P::Term; 3],
    ) -> Result<(), ReasoningError<P::Error>>
    where
        S: Rdf12TripleTermStore<Term = P::Term, Error = P::Error>,
    {
        Rdf12PropositionConstructor::cancel(store)?;
        let quoted = &self.rule.creations[0].triple;
        let Some(bindings) = quoted.bind(&candidate, self.rule.unbound()) else {
            return Ok(());
        };
        for premise in self.rule.evidence(&bindings) {
            let mut probe = self
                .source
                .scan(premise.clone().map(Some))
                .await
                .map_err(ReasoningError::Storage)?;
            let mut found = false;
            while let Some(row) = self
                .constructor
                .next(&mut probe, store, &mut self.report)
                .await?
            {
                if row != premise {
                    return Err(ReasoningError::InvalidProbe);
                }
                found = true;
            }
            if !found {
                return Ok(());
            }
        }
        let mut constructed = Constructed {
            maximum: self.constructor.limits.inferred,
            inferred: self.report.inferred,
        };
        constructed.found(store, &self.rule, bindings).await?;
        self.report.inferred = constructed.inferred;
        Ok(())
    }
    pub(super) async fn selected<S>(
        &mut self,
        store: &mut S,
        candidate: [P::Term; 3],
    ) -> Result<(), ReasoningError<P::Error>>
    where
        S: Rdf12TripleTermStore<Term = P::Term, Error = P::Error>,
    {
        self.constructor.charge(store, &mut self.report).await?;
        self.candidate(store, candidate).await
    }
}
