mod attempt;
mod case_store;
mod cases;
mod closure;
mod consistency;
mod model;
mod numeric_consistency;
mod preparation;
mod target_typing;
use attempt::Attempt;
use cases::ValueCases;
use model::SchemaModel;
use preparation::{ClosedSource, Prepared};

use super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12SchemaOutcome,
};
use crate::{
    entailment::{
        EntailmentError, IriTermAccess, ValueModelLimits, matcher::State, values::Quotient,
    },
    reasoning::{
        LiteralRuleSelection, ReasoningStore, RunLimits, TripleCursor, TripleSource, ValueCaseStore,
    },
};
use std::num::{NonZeroU32, NonZeroU64};

/// Checked ordinary-schema entailment and mandatory-map source consistency.
///
/// `run` uses literal-free inputs and caller-owned spilled scratch.
/// `check_consistency` also admits streamed object literals under the default map.
///
/// Source roots may contain ordinary data, ordinary named subclass/subproperty or
/// domain/range declarations, types into ordinary named classes, and the three
/// schema forms admitted by `Rdfs12FragmentEntailment`. Literal-free descriptions
/// using `rdf:subject`, `rdf:predicate`, `rdf:object` and `rdf:type rdf:Statement`
/// are also admitted. These fields assert neither the described SPO nor identity
/// between describing resources. Explicit `rdf:type rdfs:Class` and types into
/// the unconstrained legacy name `rdfs:Property` are admitted; that name is not
/// an alias for `rdf:Property`. Other reserved source
/// schema remains unsupported, except literal-free `rdfs:member` roots. Numbered
/// membership predicates in the asserted source remain excluded. The fourteen-clause
/// executor is reused unchanged.
/// An additional domain of `rdf:type` may name an ordinary class; universal
/// ordinary class extensions satisfy it without forcing subclass declarations.
pub struct Rdfs12SchemaEntailment {
    fragment: Rdfs12FragmentEntailment,
    structural: RunLimits,
}
impl Rdfs12SchemaEntailment {
    /// Bound admission, cumulative identity/matching work and the structural fixpoint.
    pub const fn new(fragment: Rdfs12FragmentLimits, structural: RunLimits) -> Self {
        Self {
            fragment: Rdfs12FragmentEntailment::new(fragment),
            structural,
        }
    }

    /// Admit both complete immutable inputs, validate fresh scratch, then close and match.
    ///
    /// All inputs share one stable term-identity domain, including scoped blanks
    /// and recursive triple terms. Independent dictionaries are not translated.
    /// Scratch must initially
    /// contain exactly the selected asserted source, have no prior inferred state,
    /// and remain exclusive throughout. Both streamed inclusions are checked before
    /// rule writes. Source/target snapshots must remain immutable across scratch
    /// writes, as required by `TripleSource`; never pass a live aliased graph.
    /// Keep input snapshot identities and the completed profile identity with the
    /// result. A failed ordinary target projection or an absent ground ordinary-name
    /// domain/range declaration can supply a negative verdict. The latter uses
    /// the original asserted source, not class/property extension inclusion.
    /// A canonical numbered membership target root is false in the same model's
    /// empty numbered relations, including for existential endpoints.
    /// A missing subclass path between distinct ordinary named classes is checked
    /// against the completed closure, never against raw source absence.
    /// Target typings into `rdfs:Literal` and datatype classes are decided.
    /// Other unresolved standard constraints remain unsupported.
    ///
    /// Every default value space is infinite, so no value case arises and plain
    /// scratch suffices; see [`Self::run_selected`] for selected datatypes.
    ///
    /// # Errors
    /// Input/scratch mismatch, storage or cancellation failure, or any exhausted
    /// admission/core/matching budget aborts the attempt. Discard the entire scratch
    /// on error; never retry by treating partial closure as the selected source.
    /// The caller alone owns publication and must recheck input currentness.
    pub async fn run<S, D, E, A>(
        &self,
        source: &S,
        scratch: &mut D,
        target: &E,
        access: &A,
    ) -> Result<Rdfs12SchemaOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        // The default map has only infinite regions: no resource is constrained.
        let limits = ValueModelLimits::new(
            NonZeroU32::MIN,
            NonZeroU32::MIN,
            NonZeroU64::MIN,
            self.structural.inferred(),
        );
        let selection = LiteralRuleSelection::from(&[]);
        let prepared = self
            .prepare(source, scratch, target, access, selection, limits)
            .await?;
        match prepared {
            Prepared::Decided(outcome) => Ok(outcome),
            Prepared::Closed(closed) => {
                let ClosedSource {
                    attempt, closure, ..
                } = *closed;
                self.decide_single(attempt, source, &closure, target, access, scratch)
                    .await
            }
        }
    }

    /// Decide like [`Self::run`] under an explicitly selected datatype map.
    ///
    /// The selection adds its numeric and XMLLiteral datatypes to the mandatory
    /// map. Besides the ordinary schema grammar, the source may declare the
    /// selected datatypes as in `check_numeric_consistency`, type a term by a
    /// fixed datatype class, and declare such a class as `rdfs:domain` or
    /// `rdfs:range` of an ordinary property. The fixed datatype classes are
    /// `rdfs:Literal` and the default and selected datatypes. A resource the
    /// closure types by mapped datatypes denotes a literal value of their
    /// intersection. It is typed by every datatype containing that intersection;
    /// those typings are entailed and closed again.
    ///
    /// A resource gets a value of its own when enough values with exactly its
    /// entailed datatypes exist. The other resources are given values by cases,
    /// in every way that matters for entailment: a case picks a smaller set of
    /// values, or equates resources when values run out. Each case is closed
    /// separately in scratch from `ValueCaseStore::open_case`, because an equated
    /// property or class changes the applicable rules, and those consequences can
    /// constrain further resources. The target is entailed exactly when it holds in
    /// every consistent case; the source is `Inconsistent` when no case is.
    /// `models` bounds the retained resources and the closed cases.
    ///
    /// `DatatypeRestrictedExtension` remains for a case that could equate a triple
    /// term or a name of the RDF, RDFS or XSD vocabulary with another resource, or
    /// equates a component of a triple term typed by a datatype. A
    /// resource typed only by `rdfs:Literal` denotes itself. Sources and targets
    /// remain literal-free.
    ///
    /// A missing subproperty path between distinct ordinary named properties is
    /// checked against the completed closure, as for subclass paths.
    ///
    /// # Errors
    /// As for [`Self::run`]. An exhausted value-model bound is an error, never a
    /// verdict.
    pub async fn run_selected<S, D, E, A>(
        &self,
        source: &S,
        scratch: &mut D,
        target: &E,
        access: &A,
        selected: impl Into<LiteralRuleSelection>,
        models: ValueModelLimits,
    ) -> Result<Rdfs12SchemaOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        D: ValueCaseStore<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let prepared = self
            .prepare(source, scratch, target, access, selected.into(), models)
            .await?;
        let ClosedSource {
            attempt,
            catalogue,
            closure,
            resources,
        } = match prepared {
            Prepared::Decided(outcome) => return Ok(outcome),
            Prepared::Closed(closed) => *closed,
        };
        if resources.constrained.is_empty() {
            return self
                .decide_single(attempt, source, &closure, target, access, scratch)
                .await;
        }
        ValueCases {
            checker: self,
            catalogue: &catalogue,
            source,
            closure: &closure,
            target,
            access,
            limits: models,
        }
        .decide(attempt, resources, scratch)
        .await
    }

    // One model decides: every typed resource has a value of its own.
    async fn decide_single<S, C, E, A, D>(
        &self,
        mut attempt: Attempt<S::Term>,
        source: &S,
        closure: &C,
        target: &E,
        access: &A,
        scratch: &mut D,
    ) -> Result<Rdfs12SchemaOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        C: TripleSource<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        let refutation = SchemaModel {
            source,
            closure,
            target,
            access,
            quotient: &Quotient::default(),
        }
        .refute(self, &mut attempt, scratch)
        .await?;
        Self::cancelled(scratch, access)?;
        Ok(match refutation {
            Some(refutation) => attempt.refuted(refutation),
            None => attempt.satisfied(),
        })
    }

    pub(super) fn cancelled<D, A>(
        scratch: &D,
        access: &A,
    ) -> Result<(), Rdfs12FragmentError<D::Term, D::Error>>
    where
        D: ReasoningStore,
        A: IriTermAccess<Term = D::Term, Error = D::Error>,
    {
        if scratch.is_cancelled() {
            return Err(Rdfs12FragmentError::Cancelled);
        }
        Rdfs12FragmentEntailment::cancelled(access)
    }

    async fn inclusion<S, E, A, D>(
        source: &S,
        expected: &E,
        access: &A,
        work: &mut State,
        scratch: &mut D,
    ) -> Result<(), Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        Self::cancelled(scratch, access)?;
        work.step(access)
            .await
            .map_err(Rdfs12FragmentError::Search)?;
        let mut rows = source
            .scan([None, None, None])
            .await
            .map_err(|e| Rdfs12FragmentError::Search(EntailmentError::Storage(e)))?;
        loop {
            Self::cancelled(scratch, access)?;
            work.step(access)
                .await
                .map_err(Rdfs12FragmentError::Search)?;
            let row = rows
                .next()
                .await
                .map_err(|e| Rdfs12FragmentError::Search(EntailmentError::Storage(e)))?;
            Self::cancelled(scratch, access)?;
            let Some(row) = row else {
                break;
            };
            Self::cancelled(scratch, access)?;
            work.step(access)
                .await
                .map_err(Rdfs12FragmentError::Search)?;
            let mut probe = expected
                .scan(row.clone().map(Some))
                .await
                .map_err(|e| Rdfs12FragmentError::Search(EntailmentError::Storage(e)))?;
            let mut found = false;
            loop {
                Self::cancelled(scratch, access)?;
                work.step(access)
                    .await
                    .map_err(Rdfs12FragmentError::Search)?;
                let candidate = probe
                    .next()
                    .await
                    .map_err(|e| Rdfs12FragmentError::Search(EntailmentError::Storage(e)))?;
                Self::cancelled(scratch, access)?;
                let Some(candidate) = candidate else {
                    break;
                };
                if candidate != row {
                    return Err(Rdfs12FragmentError::InitialProbe {
                        expected: row,
                        observed: candidate,
                    });
                }
                found = true;
            }
            if !found {
                return Err(Rdfs12FragmentError::InitialState { triple: row });
            }
        }
        Self::cancelled(scratch, access)
    }
}
