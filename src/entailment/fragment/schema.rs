use super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12FragmentRestriction,
    Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaConsistencyReport, Rdfs12SchemaOutcome,
    Rdfs12SchemaRefutation, Rdfs12SchemaReport,
    admission::{Admission, SourceGrammar},
    schema_store::CancelledStore,
};
use crate::{
    entailment::{EntailmentError, IriTermAccess, matcher::State},
    reasoning::{
        ExecutionProfile, LiteralRole, Reasoner, ReasoningStore, RunLimits, TripleCursor,
        TripleSource,
    },
};

/// Checked literal-free ordinary-schema decisions using caller-owned spilled scratch.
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

    /// Prove source consistency by complete admission to the ordinary-schema model.
    ///
    /// The same literal-free grammar as `run` admits a standard interpretation
    /// with universal ordinary class extensions and ordinary property extensions
    /// propagated along asserted subproperty paths. The fixed default datatype
    /// classes retain their exact value spaces. This is existence of a model,
    /// not absence of diagnostics or failed search for inconsistency.
    /// The Statement class can contain IR; each reification-field relation
    /// contains its asserted source pairs. Their standard domain/range constraints
    /// hold without creating ordinary property pairs or identifying resources.
    /// The member relation likewise contains its asserted pairs; every numbered
    /// membership relation can remain empty under this source grammar.
    ///
    /// Only RDF 1.2's mandatory default datatype map is supported; this method
    /// does not accept additional recognition or a modified map. The selected
    /// source and its term dictionary must stay immutable throughout. Keep their
    /// identities and this implementation identity alongside the observation.
    /// No scratch, closure, target, literal payload or graph-sized state is used.
    /// Only the fragment's traversal and IRI budgets apply, not its search budget
    /// or the structural fixpoint budget.
    ///
    /// # Errors
    /// Storage, metadata, cancellation and exhausted traversal/IRI budgets abort
    /// admission, including failures at final EOF. Unsupported syntax/schema
    /// gives no verdict; in particular it is not evidence of inconsistency.
    pub async fn check_consistency<S, A>(
        &self,
        source: &S,
        access: &A,
    ) -> Result<Rdfs12SchemaConsistencyOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let admitted = self
            .fragment
            .admit_grammar(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::OrdinarySchema,
            )
            .await?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        Ok(match admitted {
            Admission::Accepted { count, .. } => {
                Rdfs12SchemaConsistencyOutcome::Consistent(Rdfs12SchemaConsistencyReport {
                    source_occurrences: count,
                })
            }
            Admission::Unsupported {
                restriction,
                occurrence,
            } => Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction,
                occurrence,
            },
        })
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
        Self::cancelled(scratch, access)?;
        let source_occurrences = match self
            .fragment
            .admit_grammar(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::OrdinarySchema,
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
