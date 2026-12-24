use super::{Rdfs12Finding, Rdfs12FindingSink, view::SoundView};
use crate::{
    entailment::{
        NumericValueError, NumericValueLimits, Rdf12SelectedMap, ValueModelLimits,
        numeric::values::Recognition, rdf::SelectedReads, values::ValueCatalogue,
    },
    reasoning::{
        Cardinality, EqualityConflict, EqualityConflicts, EqualityRound, Evidence, Inference,
        ListRound, LiteralError, LiteralRuleSelection, LiteralTermAccess, MalformedList,
        OwlViolation, OwlViolations, PairRound, Rdf12LiteralValidator, ReasoningError,
        ReasoningStore, Review, RoundStep, RuleConstant, RuleRound,
    },
};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::{num::NonZeroU64, sync::Arc};

/// A store that refuses the tuples no interpretation of the datatype map satisfies.
///
/// Three kinds of tuple are false whatever the rest of the graph says: a literal
/// typed by a datatype that lacks its value, a datatype typed as a literal value,
/// and a false inclusion between two datatypes. The guard reports each one
/// instead of storing it, so nothing is derived from it.
pub(super) struct Guard<'a, S: ReasoningStore, A, D> {
    store: &'a mut S,
    literals: LiteralValues<'a, A>,
    sink: &'a mut D,
    rules: DatatypeFacts<'a, S::Term>,
    refuted: Arc<[[S::Term; 3]]>,
    pub findings: u64,
}

/// The mapped datatypes as terms, with what holds between them.
pub(super) struct DatatypeFacts<'a, T> {
    catalogue: &'a ValueCatalogue<T>,
    subclass: T,
    /// For each class of the catalogue, the datatypes that contain its values.
    // bounded: one set per mapped datatype.
    includes: Vec<RdfMappedDatatypeSet>,
    /// For each class, the datatypes of which every literal in the source has a
    /// value in it.
    // bounded: one set per mapped datatype.
    certain: Vec<RdfMappedDatatypeSet>,
}
impl<'a, T: Clone + Eq> DatatypeFacts<'a, T> {
    /// `unvalued` holds the datatypes of source literals without a known value.
    pub fn new(
        catalogue: &'a ValueCatalogue<T>,
        subclass: T,
        unvalued: RdfMappedDatatypeSet,
    ) -> Self {
        let includes: Vec<_> = catalogue
            .classes
            .iter()
            .map(|(datatype, _)| catalogue.entailed([*datatype].into_iter().collect()))
            .collect();
        let certain = catalogue
            .classes
            .iter()
            .map(|(superset, _)| {
                catalogue
                    .classes
                    .iter()
                    .zip(&includes)
                    .filter(|((subset, _), includes)| {
                        includes.contains(*superset) && !unvalued.contains(*subset)
                    })
                    .map(|((subset, _), _)| *subset)
                    .collect()
            })
            .collect();
        Self {
            catalogue,
            subclass,
            includes,
            certain,
        }
    }
    fn class(&self, term: &T) -> Option<usize> {
        let mut classes = self.catalogue.classes.iter();
        classes.position(|(_, class)| class == term)
    }
    /// Which tuples [`Guard::admits`] has to see.
    fn review(&self) -> Review<T> {
        let classes = self.catalogue.classes.iter().zip(&self.certain);
        Review {
            rdf_type: self.catalogue.rdf_type.clone(),
            subclass: self.subclass.clone(),
            classes: classes
                .map(|((_, class), certain)| (class.clone(), *certain))
                .collect(),
            map: self.catalogue.map,
        }
    }
    /// The finding for a tuple about two mapped datatypes, if it is false.
    pub fn refute(&self, [subject, predicate, object]: &[T; 3]) -> Option<Rdfs12Finding<T>> {
        let is_typing = *predicate == self.catalogue.rdf_type;
        if !is_typing && *predicate != self.subclass {
            return None;
        }
        let (object, subject) = (self.class(object)?, self.class(subject)?);
        let datatype = |class: usize| self.catalogue.classes[class].0;
        if is_typing {
            return Some(Rdfs12Finding::DatatypeAsValue {
                member: datatype(subject),
                datatype: datatype(object),
            });
        }
        let superset = datatype(object);
        (!self.includes[subject].contains(superset)).then(|| {
            Rdfs12Finding::FalseDatatypeInclusion {
                subset: datatype(subject),
                superset,
            }
        })
    }
}

/// Decides whether single literals have a known value.
struct LiteralValues<'a, A> {
    access: &'a A,
    selected: LiteralRuleSelection,
    limits: NumericValueLimits,
}
impl<A: LiteralTermAccess> LiteralValues<'_, A> {
    async fn has_value(&self, literal: &A::Term) -> Result<bool, A::Error> {
        let Some(mut reader) = self.access.open_literal(literal).await? else {
            return Ok(false);
        };
        let inspected = Rdf12LiteralValidator::new(u64::MAX)
            .inspect(&mut reader)
            .await;
        match inspected {
            Err(LiteralError::Storage(error)) => return Err(error),
            Ok(inspected) if inspected.report.datatype.is_some() => {
                return Ok(inspected.violation.is_none());
            }
            _ => {}
        }
        let Some(mut reader) = self.access.open_literal(literal).await? else {
            return Ok(false);
        };
        // One literal of at most `maximum_literal` bytes needs few steps.
        let map = Rdf12SelectedMap::new(
            self.selected,
            self.limits,
            NonZeroU64::MAX,
            ValueModelLimits::MINIMUM,
        );
        let recognition = Recognition::Selected;
        match SelectedReads::new(map)
            .value(&mut reader, recognition)
            .await
        {
            Ok(value) => Ok(value.is_some()),
            Err(NumericValueError::Storage(error)) => Err(error),
            Err(_) => Ok(false),
        }
    }
}

impl<'a, S, A, D> Guard<'a, S, A, D>
where
    S: ReasoningStore,
    A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
{
    pub fn new(
        store: &'a mut S,
        access: &'a A,
        sink: &'a mut D,
        rules: DatatypeFacts<'a, S::Term>,
        map: Option<Rdf12SelectedMap>,
    ) -> Self {
        Self {
            store,
            literals: LiteralValues {
                access,
                selected: map.map(|map| map.selection()).unwrap_or_default(),
                limits: NumericValueLimits {
                    maximum_literal: map.map_or(0, |map| map.values.maximum_literal),
                    maximum_total: u64::MAX,
                },
            },
            sink,
            rules,
            refuted: Arc::new([]),
            findings: 0,
        }
    }
    pub async fn record(&mut self, finding: Rdfs12Finding<S::Term>) -> Result<(), S::Error> {
        self.findings += 1;
        self.sink.record(finding).await
    }
    /// Report an assertion that is false, and keep the rules from reading it.
    pub async fn refute_assertion(&mut self, triple: &[S::Term; 3]) -> Result<(), S::Error> {
        let Some(finding) = self.rules.refute(triple) else {
            return Ok(());
        };
        let known = self.refuted.iter().cloned();
        self.refuted = known.chain([triple.clone()]).collect();
        self.record(finding).await
    }

    /// Whether the tuple may be stored. A refused one is reported.
    async fn admits(&mut self, inference: &Inference<S::Term>) -> Result<bool, S::Error> {
        let triple = &inference.triple;
        if let Some(finding) = self.rules.refute(triple) {
            self.record(finding).await?;
            return Ok(false);
        }
        if triple[1] != self.rules.catalogue.rdf_type {
            return Ok(true);
        }
        let Some(class) = self.rules.class(&triple[2]) else {
            return Ok(true);
        };
        let map = self.rules.catalogue.map;
        if !self
            .literals
            .access
            .has_datatype_in(&triple[0], map)
            .await?
        {
            return Ok(true);
        }
        let certain = self.rules.certain[class];
        if self.literals.access.has_datatype_in(&triple[0], certain).await?
            // The typings that follow from the literal's value are all stored.
            || self.store.contains(triple).await?
        {
            return Ok(true);
        }
        // A literal without a known value was reported where it occurs.
        if self.literals.has_value(&triple[0]).await? {
            let finding = Rdfs12Finding::LiteralOutsideDatatype {
                literal: triple[0].clone(),
                datatype: self.rules.catalogue.classes[class].0,
                statement: self.statement(inference),
            };
            self.record(finding).await?;
        }
        Ok(false)
    }
    /// The premise that has the literal as its object.
    fn statement(&self, inference: &Inference<S::Term>) -> Option<[S::Term; 3]> {
        let Evidence::Rule { premises, .. } = &inference.evidence else {
            return None;
        };
        premises
            .iter()
            .find(|premise| premise[2] == inference.triple[0])
            .cloned()
    }
}

impl<S, A, D> ReasoningStore for Guard<'_, S, A, D>
where
    S: ReasoningStore,
    A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    type Snapshot = SoundView<S::Snapshot>;
    async fn resolve_iri(&mut self, iri: &str) -> Result<S::Term, S::Error> {
        self.store.resolve_iri(iri).await
    }
    async fn resolve_constant(
        &mut self,
        constant: &RuleConstant,
    ) -> Result<Option<S::Term>, S::Error> {
        self.store.resolve_constant(constant).await
    }
    async fn snapshot(&mut self) -> Result<Self::Snapshot, S::Error> {
        Ok(SoundView {
            graph: self.store.snapshot().await?,
            refuted: self.refuted.clone(),
        })
    }
    async fn contains(&mut self, triple: &[S::Term; 3]) -> Result<bool, S::Error> {
        self.store.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<S::Term>) -> Result<bool, S::Error> {
        Ok(self.admits(&inference).await? && self.store.insert_inferred(inference).await?)
    }
    async fn stage(&mut self, inference: Inference<S::Term>) -> Result<u64, S::Error> {
        if self.admits(&inference).await? {
            self.store.stage(inference).await
        } else {
            Ok(0)
        }
    }
    async fn settle(&mut self) -> Result<u64, S::Error> {
        self.store.settle().await
    }
    async fn begin_round(
        &mut self,
        round: RuleRound<'_, Self::Snapshot>,
    ) -> Result<bool, S::Error> {
        let round = RuleRound {
            rules: round.rules,
            view: &round.view.graph,
            earlier: round.earlier.map(|earlier| &earlier.graph),
            hidden: self.refuted.clone(),
            // No tuple comes from a rule that finds contradictions.
            review: (!round.reports).then(|| self.rules.review()),
            reports: round.reports,
        };
        self.store.begin_round(round).await
    }
    async fn begin_equality(
        &mut self,
        round: EqualityRound<'_, Self::Snapshot>,
    ) -> Result<bool, S::Error> {
        let round = EqualityRound {
            vocabulary: round.vocabulary,
            earlier: round.earlier.map(|earlier| &earlier.graph),
            review: Some(self.rules.review()),
        };
        self.store.begin_equality(round).await
    }
    async fn begin_pairs(
        &mut self,
        round: PairRound<'_, Self::Snapshot>,
    ) -> Result<bool, S::Error> {
        let round = PairRound {
            view: &round.view.graph,
            names: round.names,
            rules: round.rules,
            hidden: self.refuted.clone(),
        };
        self.store.begin_pairs(round).await
    }
    async fn next_equal_values(&mut self) -> Result<Option<[S::Term; 2]>, S::Error> {
        self.store.next_equal_values().await
    }
    async fn begin_lists(
        &mut self,
        round: ListRound<'_, Self::Snapshot>,
    ) -> Result<Option<Vec<usize>>, S::Error> {
        let round = ListRound {
            lists: round.lists,
            rdf_type: round.rdf_type,
            view: &round.view.graph,
            earlier: round.earlier.map(|earlier| &earlier.graph),
            hidden: self.refuted.clone(),
            review: Some(self.rules.review()),
        };
        self.store.begin_lists(round).await
    }
    async fn next_step(&mut self) -> Result<RoundStep<S::Term>, S::Error> {
        self.store.next_step().await
    }
    async fn cardinality(&mut self, literal: &S::Term) -> Result<Cardinality, S::Error> {
        self.store.cardinality(literal).await
    }
    async fn malformed_list(
        &mut self,
        statement: [S::Term; 3],
        reason: MalformedList,
    ) -> Result<(), S::Error> {
        self.store.malformed_list(statement, reason).await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}

/// Reports each equality that cannot be, and goes on without it, and each violation.
pub(super) struct Reported;
impl<S, A, D> EqualityConflicts<Guard<'_, S, A, D>> for Reported
where
    S: ReasoningStore,
    A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
{
    async fn record(
        &mut self,
        store: &mut Guard<'_, S, A, D>,
        conflict: EqualityConflict<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        let recorded = store.record(Rdfs12Finding::EqualityConflict(conflict));
        recorded.await.map_err(ReasoningError::Storage)
    }
}
impl<S, A, D> OwlViolations<Guard<'_, S, A, D>> for Reported
where
    S: ReasoningStore,
    A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
{
    async fn found(
        &mut self,
        store: &mut Guard<'_, S, A, D>,
        violation: OwlViolation<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        let recorded = store.record(Rdfs12Finding::OwlViolation(violation));
        recorded.await.map_err(ReasoningError::Storage)
    }
}
