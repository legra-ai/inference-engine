use super::{
    super::{
        Rdfs12FragmentError, Rdfs12FragmentRestriction, Rdfs12SchemaOutcome,
        Rdfs12SchemaRefutation, evidence::IriKind, schema_store::CancelledStore,
    },
    Attempt, Rdfs12SchemaEntailment, SchemaModel,
    case_store::CaseOverlay,
    closure::ValueClosure,
};
use crate::{
    entailment::{
        IriTermAccess, ValueModelError, ValueModelLimits,
        values::{
            Assignments, Denotation, FixedValue, LiteralFree, Quotient, QuotientTerms,
            TypedResources, ValueCatalogue, ValueResources,
        },
    },
    reasoning::{
        Evidence, Inference, ReasoningStore, TermOccurrence, TripleSource, ValueCaseStore,
    },
};
use rdf_reasoning::RdfMappedDatatypeSet;

/// The values one case has chosen so far, relative to the source closure.
#[derive(Clone)]
struct ValueCase<T> {
    /// Resources the case equates.
    quotient: Quotient<T>,
    /// Distinct chosen values of regions without a value for every resource.
    fixed: Vec<FixedValue<T>>,
    // bounded: `ValueModelLimits::resources` choices along one case path.
    typings: Vec<(T, RdfMappedDatatypeSet)>,
    choices: u32,
}

/// One open case and the choices left for the resources it constrains.
struct Level<'a, T> {
    case: ValueCase<T>,
    assignments: Assignments<'a, T, ValueResources<T>>,
}

type ExtendedCase<T, E> =
    Result<Result<ValueCase<T>, TermOccurrence<T>>, Rdfs12FragmentError<T, E>>;

/// What closing one case established.
enum CaseResult<T> {
    /// No model gives the chosen values; the source has none in this case.
    Contradiction(TermOccurrence<T>),
    /// The ordinary-schema model does not cover an equality of this case.
    Unsupported(TermOccurrence<T>),
    /// The case's model falsifies the target.
    Refuted(Rdfs12SchemaRefutation<T>),
    /// The case has a model; no checked condition falsifies the target in it.
    Satisfied,
    /// Consequences of the case constrain more resources.
    Open(ValueResources<T>),
}

/// Depth-first search over the value cases of one closed source.
pub(super) struct ValueCases<'a, S: TripleSource, C, E, A> {
    pub checker: &'a Rdfs12SchemaEntailment,
    pub catalogue: &'a ValueCatalogue<S::Term>,
    pub source: &'a S,
    pub closure: &'a C,
    pub target: &'a E,
    pub access: &'a A,
    pub limits: ValueModelLimits,
}
impl<S, C, E, A> ValueCases<'_, S, C, E, A>
where
    S: TripleSource,
    C: TripleSource<Term = S::Term, Error = S::Error>,
    E: TripleSource<Term = S::Term, Error = S::Error>,
    A: IriTermAccess<Term = S::Term, Error = S::Error>,
{
    /// Decide the target in every case of the constrained `resources`.
    pub async fn decide<D>(
        &self,
        mut attempt: Attempt<S::Term>,
        resources: ValueResources<S::Term>,
        scratch: &mut D,
    ) -> Result<Rdfs12SchemaOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        D: ValueCaseStore<Term = S::Term, Error = S::Error>,
    {
        let restricted = |occurrence| Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::DatatypeRestrictedExtension,
            occurrence,
        };
        // bounded: each level chooses values for at least one more resource.
        let mut levels = vec![self.level(ValueCase::root(), resources)];
        let mut contradiction = None;
        let mut unsupported = None;
        let mut satisfied = false;
        while let Some(level) = levels.last_mut() {
            if !level.assignments.advance() {
                levels.pop();
                continue;
            }
            if attempt.values.cases == self.limits.models() {
                return Err(ValueModelError::ModelLimit.into());
            }
            attempt.values.cases += 1;
            let case = match self.extend(level).await? {
                Ok(case) => case,
                Err(occurrence) => {
                    unsupported.get_or_insert(occurrence);
                    continue;
                }
            };
            match self.close(&case, &mut attempt, scratch).await? {
                CaseResult::Refuted(refutation) => return Ok(attempt.refuted(refutation)),
                CaseResult::Satisfied => satisfied = true,
                CaseResult::Contradiction(occurrence) => {
                    contradiction.get_or_insert(occurrence);
                }
                CaseResult::Unsupported(occurrence) => {
                    unsupported.get_or_insert(occurrence);
                }
                CaseResult::Open(resources) => levels.push(self.level(case, resources)),
            }
        }
        Rdfs12SchemaEntailment::cancelled(scratch, self.access)?;
        Ok(match (unsupported, contradiction) {
            (Some(occurrence), _) => restricted(occurrence),
            (None, Some(occurrence)) if !satisfied => {
                Rdfs12SchemaOutcome::Inconsistent { occurrence }
            }
            (None, _) => attempt.satisfied(),
        })
    }

    fn level(
        &self,
        case: ValueCase<S::Term>,
        resources: ValueResources<S::Term>,
    ) -> Level<'_, S::Term> {
        Level {
            case,
            assignments: Assignments::new(self.catalogue, resources),
        }
    }

    // Close the case in its own scratch and check the target in its model.
    async fn close<D>(
        &self,
        case: &ValueCase<S::Term>,
        attempt: &mut Attempt<S::Term>,
        scratch: &mut D,
    ) -> Result<CaseResult<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        D: ValueCaseStore<Term = S::Term, Error = S::Error>,
    {
        Rdfs12SchemaEntailment::cancelled(scratch, self.access)?;
        let opened = scratch
            .open_case()
            .await
            .map_err(ValueModelError::Storage)?;
        let mut overlay = CaseOverlay {
            parent: scratch,
            closure: self.closure,
            quotient: &case.quotient,
            case: opened,
        };
        self.assume(case, &mut overlay).await?;
        let terms = QuotientTerms {
            access: self.access,
            quotient: &case.quotient,
        };
        let closed = self
            .checker
            .close_values(
                &mut CancelledStore {
                    store: &mut overlay,
                    access: self.access,
                },
                &LiteralFree(&terms),
                self.catalogue,
                &case.fixed,
                self.limits,
                &mut attempt.structural,
            )
            .await?;
        let (closure, resources) = match closed {
            ValueClosure::Closed {
                snapshot,
                resources,
            } => (snapshot, resources),
            ValueClosure::Contradiction(occurrence) => {
                return Ok(CaseResult::Contradiction(occurrence));
            }
        };
        if let Some(occurrence) = self.congruent_values(&closure, &terms).await? {
            return Ok(CaseResult::Unsupported(occurrence));
        }
        if !resources.constrained.is_empty() {
            return Ok(CaseResult::Open(resources));
        }
        let refutation = SchemaModel {
            source: self.source,
            closure: &closure,
            target: self.target,
            access: self.access,
            quotient: &case.quotient,
        }
        .refute(self.checker, attempt, scratch)
        .await?;
        Ok(refutation.map_or(CaseResult::Satisfied, CaseResult::Refuted))
    }

    // Stage the typings of the case's chosen values.
    async fn assume<K: ReasoningStore<Term = S::Term, Error = S::Error>>(
        &self,
        case: &ValueCase<S::Term>,
        store: &mut K,
    ) -> Result<(), Rdfs12FragmentError<S::Term, S::Error>> {
        for (term, profile) in &case.typings {
            for datatype in profile.iter() {
                store
                    .insert_inferred(Inference {
                        triple: [
                            case.quotient.representative(term).clone(),
                            self.catalogue.rdf_type.clone(),
                            self.catalogue.class(datatype).clone(),
                        ],
                        evidence: Evidence::ValueAssignment { datatype },
                    })
                    .await
                    .map_err(ValueModelError::Storage)?;
            }
        }
        Ok(())
    }

    // The case with the current assignment's choices added, or the typing of a
    // resource that the ordinary-schema model cannot equate.
    async fn extend(&self, level: &Level<'_, S::Term>) -> ExtendedCase<S::Term, S::Error> {
        let mut case = level.case.clone();
        // bounded: one entry per new distinct value of this assignment.
        let mut opened: Vec<(usize, usize)> = Vec::new();
        for (term, denotation) in level.assignments.current() {
            if case.choices == self.limits.resources() {
                return Err(ValueModelError::ResourceLimit.into());
            }
            case.choices += 1;
            let Denotation::Token { id, region } = *denotation else {
                unreachable!("literal-free graphs name no value")
            };
            let profile = self.catalogue.regions[region].profile();
            if level.assignments.is_ample(region) {
                case.typings.push((term.clone(), profile));
                continue;
            }
            let shared = if id < level.case.fixed.len() {
                Some(id)
            } else {
                opened.iter().find(|(o, _)| *o == id).map(|(_, i)| *i)
            };
            let Some(index) = shared else {
                opened.push((id, case.fixed.len()));
                case.fixed.push(FixedValue {
                    term: term.clone(),
                    region,
                });
                case.typings.push((term.clone(), profile));
                continue;
            };
            let holder = case.fixed[index].term.clone();
            for equated in [&holder, term] {
                if !self.is_equatable(equated).await? {
                    return Ok(Err(self.typing(equated, profile)));
                }
            }
            // A named representative keeps an equated property an IRI.
            let blank = self
                .access
                .is_blank(&holder)
                .await
                .map_err(ValueModelError::Storage)?;
            let (representative, other) = if blank {
                (term.clone(), holder)
            } else {
                (holder, term.clone())
            };
            case.quotient.merge(representative.clone(), &other);
            case.fixed[index].term = representative;
        }
        Ok(Ok(case))
    }

    // A triple term has components and a reserved name has a fixed meaning; the
    // ordinary-schema model covers no equality with another resource for them.
    async fn is_equatable(
        &self,
        term: &S::Term,
    ) -> Result<bool, Rdfs12FragmentError<S::Term, S::Error>> {
        if self
            .access
            .triple_term(term)
            .await
            .map_err(ValueModelError::Storage)?
            .is_some()
        {
            return Ok(false);
        }
        Ok(self
            .access
            .iri(term, self.checker.fragment.limits.iri_bytes)
            .await
            .map_err(ValueModelError::Storage)?
            .is_none_or(|iri| IriKind::inspect(iri.as_ref()) == IriKind::Ordinary))
    }

    // A typed triple term with an equated component: it equals every congruent
    // triple term, so its value is not a free choice.
    async fn congruent_values<K>(
        &self,
        closure: &K,
        terms: &QuotientTerms<'_, A>,
    ) -> Result<Option<TermOccurrence<S::Term>>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        K: TripleSource<Term = S::Term, Error = S::Error>,
    {
        if terms.quotient.is_identity() {
            return Ok(None);
        }
        let access = LiteralFree(terms);
        let mut typed = TypedResources::new(closure, self.catalogue, &access);
        while let Some(resource) = typed.next().await? {
            if terms
                .is_congruence_affected(&resource.term)
                .await
                .map_err(ValueModelError::Storage)?
            {
                return Ok(Some(self.typing(&resource.term, resource.typing)));
            }
        }
        Ok(None)
    }

    fn typing(&self, term: &S::Term, typing: RdfMappedDatatypeSet) -> TermOccurrence<S::Term> {
        let datatype = typing.iter().next().expect("the resource is typed");
        Rdfs12SchemaEntailment::typing(self.catalogue, term.clone(), datatype)
    }
}

impl<T> ValueCase<T> {
    // No value is chosen yet.
    fn root() -> Self {
        Self {
            quotient: Quotient::default(),
            fixed: Vec::new(),
            typings: Vec::new(),
            choices: 0,
        }
    }
}
