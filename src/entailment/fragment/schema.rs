mod consistency;
mod datatype_extension;
mod numeric_consistency;
use datatype_extension::DatatypeValues;

use super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12FragmentRestriction,
    Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, Rdfs12SchemaReport,
    admission::{Admission, SourceGrammar},
    schema_store::CancelledStore,
};
use crate::{
    entailment::{EntailmentError, IriTermAccess, matcher::State},
    reasoning::{
        ExecutionProfile, LiteralRole, LiteralRuleSelection, Reasoner, ReasoningStore, RunLimits,
        TripleCursor, TripleSource,
    },
};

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
    /// Other unresolved standard constraints remain unsupported.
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
        self.run_selected(source, scratch, target, access, &[])
            .await
    }

    /// Decide like [`Self::run`] under an explicitly selected datatype map.
    ///
    /// The selection adds its numeric and XMLLiteral datatypes to the mandatory
    /// map. Besides the ordinary schema grammar, the source may declare the
    /// selected datatypes as in `check_numeric_consistency`, and may declare
    /// `rdfs:domain` or `rdfs:range` of an ordinary property into a fixed
    /// datatype class: a default or selected datatype, or `rdfs:Literal`. A
    /// resource the closure types by mapped datatypes denotes a fresh literal
    /// value of their intersection, typed by every datatype containing that
    /// intersection; those typings are entailed and closed again. Typings
    /// whose datatypes share no value, or a typed datatype IRI, are
    /// `Inconsistent`. When no such distinct value exists (a finite region too
    /// small for its resources, or no single minimal region) the result is
    /// `DatatypeRestrictedExtension`, never a verdict. A resource typed only by
    /// `rdfs:Literal` denotes itself. Sources and targets remain literal-free.
    ///
    /// A missing subproperty path between distinct ordinary named properties is
    /// checked against the completed closure, as for subclass paths.
    ///
    /// # Errors
    /// As for [`Self::run`].
    pub async fn run_selected<S, D, E, A>(
        &self,
        source: &S,
        scratch: &mut D,
        target: &E,
        access: &A,
        selected: impl Into<LiteralRuleSelection>,
    ) -> Result<Rdfs12SchemaOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let selection = selected.into();
        Self::cancelled(scratch, access)?;
        let source_occurrences = match self
            .fragment
            .admit_grammar(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::DatatypeSchema(selection),
            )
            .await?
        {
            Admission::Accepted { count, .. } => count,
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Rdfs12SchemaOutcome::Unsupported {
                    restriction,
                    occurrence,
                });
            }
        };
        Self::cancelled(scratch, access)?;
        let (target_occurrences, standard_constraint) = match self
            .fragment
            .admit(target, access, LiteralRole::TargetContext)
            .await?
        {
            Admission::Accepted {
                count,
                standard_constraint,
                ..
            } => (count, standard_constraint),
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Rdfs12SchemaOutcome::Unsupported {
                    restriction,
                    occurrence,
                });
            }
        };
        Self::cancelled(scratch, access)?;
        let initial = scratch
            .snapshot()
            .await
            .map_err(|error| Rdfs12FragmentError::Graph {
                role: LiteralRole::Source,
                error,
            })?;
        Self::cancelled(scratch, access)?;
        let mut work = State {
            limits: self.fragment.limits.search,
            steps: 0,
        };
        Self::inclusion(source, &initial, access, &mut work, scratch).await?;
        Self::inclusion(&initial, source, access, &mut work, scratch).await?;
        drop(initial);
        Self::cancelled(scratch, access)?;
        let initial_state_steps = work.steps;
        let structural = Reasoner::new(ExecutionProfile::RdfsCore, self.structural)
            .run(&mut CancelledStore {
                store: scratch,
                access,
            })
            .await
            .map_err(Rdfs12FragmentError::Core)?;
        Self::cancelled(scratch, access)?;
        let closure = scratch
            .snapshot()
            .await
            .map_err(|error| Rdfs12FragmentError::Graph {
                role: LiteralRole::Source,
                error,
            })?;
        Self::cancelled(scratch, access)?;
        let mut closure = closure;
        let mut structural = structural;
        match self
            .datatype_values(&closure, scratch, access, selection)
            .await?
        {
            DatatypeValues::Assigned { inferred: 0 } => {}
            DatatypeValues::Assigned { .. } => {
                // Entailed datatype typings can reach superclasses; close again.
                drop(closure);
                Self::cancelled(scratch, access)?;
                structural = Reasoner::new(ExecutionProfile::RdfsCore, self.structural)
                    .run(&mut CancelledStore {
                        store: scratch,
                        access,
                    })
                    .await
                    .map_err(Rdfs12FragmentError::Core)?;
                closure = scratch
                    .snapshot()
                    .await
                    .map_err(|error| Rdfs12FragmentError::Graph {
                        role: LiteralRole::Source,
                        error,
                    })?;
            }
            DatatypeValues::Inconsistent(occurrence) => {
                return Ok(Rdfs12SchemaOutcome::Inconsistent { occurrence });
            }
            DatatypeValues::Unsupported(occurrence) => {
                return Ok(Rdfs12SchemaOutcome::Unsupported {
                    restriction: Rdfs12FragmentRestriction::DatatypeRestrictedExtension,
                    occurrence,
                });
            }
        }
        Self::cancelled(scratch, access)?;
        let matching = self
            .fragment
            .match_ordinary(&closure, target, access, initial_state_steps)
            .await?;
        Self::cancelled(scratch, access)?;
        work.steps = matching.steps;
        let refutation = if !matching.entailed {
            Some(Rdfs12SchemaRefutation::OrdinaryProjection)
        } else if standard_constraint.is_some() {
            self.fragment
                .schema_refutation(source, &closure, target, access, &mut work, scratch)
                .await?
        } else {
            None
        };
        Self::cancelled(scratch, access)?;
        let report = Rdfs12SchemaReport {
            source_occurrences,
            target_occurrences,
            initial_state_steps,
            structural,
            matching,
            search_steps: work.steps,
        };
        Ok(if let Some(refutation) = refutation {
            Rdfs12SchemaOutcome::NotEntailed { report, refutation }
        } else if let Some(occurrence) = standard_constraint {
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                occurrence,
            }
        } else {
            Rdfs12SchemaOutcome::Entailed(report)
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
