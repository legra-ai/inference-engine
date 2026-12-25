//! Negated premises, for a store that leaves the joins to the executor.
//!
//! No relation of the program is stored here. When a match has all its values, the rule
//! that defines the relation is searched for one match with the values in question.
use super::{
    Limit, Reasoner, ReasoningError, ReasoningStore, RunLimits, RunReport, Staging, TripleCursor,
    TripleSource,
    join::{Joins, Matches},
    program::{Atom, Bindings, Negation, Relation, Rule, Slot, Stages},
    round::Round,
};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroU64, sync::Arc};

/// A part of a rule that depends on the absence of other facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverturnedPart {
    /// A negated premise.
    Not,
    /// A group with the values that were calculated for it.
    Group,
}

/// A negated premise that was true when a rule used it, and is false in the end. Or a group
/// that has other solutions in the end.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverturnedNegation<T> {
    /// The rule that used it.
    pub rule: super::RuleReference,
    /// Which part of the rule it is.
    pub part: OverturnedPart,
    /// Facts that match it now. There are several if it has several patterns.
    pub facts: super::Premises<T>,
}

/// What a store needs to find an [`OverturnedNegation`].
pub struct NegationCheck<'a, P: TripleSource> {
    /// Every tuple of the result.
    pub(crate) view: &'a P,
    pub(crate) rules: &'a Stages<P::Term>,
    /// Tuples of the view that no rule reads.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    #[cfg_attr(
        not(feature = "engine"),
        expect(dead_code, reason = "only the command evaluates rounds")
    )]
    pub(crate) hidden: Arc<[[P::Term; 3]]>,
}
impl Reasoner {
    /// Fail if a rule used a negated premise that is false in the result.
    pub(super) async fn check_negations<S: ReasoningStore>(
        &self,
        store: &mut S,
        merged: bool,
    ) -> Result<(), ReasoningError<S::Error>> {
        let program = self.applied(merged);
        if !program.is_watched() {
            return Ok(());
        }
        let program = program.resolve(store).await?;
        let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let check = NegationCheck {
            view: &view,
            rules: &program.stages,
            hidden: Arc::new([]),
        };
        let found = store.find_overturned(check).await;
        match found.map_err(ReasoningError::Storage)? {
            Some(overturned) => Err(overturned.report(store).await),
            None => Ok(()),
        }
    }
}

/// Ends a search at the first match.
struct First<T>(Option<Bindings<T>>);
enum Stopped<E> {
    Found,
    Failed(ReasoningError<E>),
}
impl<E> From<ReasoningError<E>> for Stopped<E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Failed(error)
    }
}
impl<S: ReasoningStore> Matches<S> for First<S::Term> {
    type Error = Stopped<S::Error>;
    async fn found(
        &mut self,
        _: &mut S,
        _: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        self.0 = Some(bindings);
        Err(Stopped::Found)
    }
}

/// Looks for what a negation says is absent.
struct Search<'a, T> {
    definitions: &'a [Rule<T>],
    /// Rows that were looked at.
    examined: u64,
    limit: NonZeroU64,
}
impl<T: Clone + Eq + Send + Sync> Search<'_, T> {
    /// The facts of one match, if there is any.
    async fn find<S>(
        &mut self,
        store: &mut S,
        view: &S::Snapshot,
        atom: &Atom<T>,
        bindings: &Bindings<T>,
    ) -> Result<Option<Vec<[T; 3]>>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        if atom.relation == Relation::Triple {
            let row: [T; 3] = atom.ground(bindings);
            let rows = view.scan(row.each_ref().map(|term| Some(term.clone())));
            let mut rows = rows.await.map_err(ReasoningError::Storage)?;
            let found = rows.next().await.map_err(ReasoningError::Storage)?;
            self.examined += 1;
            return Ok(found.map(|_| vec![row]));
        }
        let definition = Rule::definition(self.definitions, atom.relation);
        let values = atom.slots.iter().map(|slot| match slot {
            Slot::Constant(value) => Some(value.clone()),
            Slot::Variable(variable) => bindings[*variable].clone(),
        });
        let mut known = definition.unbound();
        for (slot, value) in definition.head.slots.iter().zip(values) {
            if let Slot::Variable(variable) = slot {
                known[*variable] = value;
            }
        }
        let mut first = First(None);
        let mut joins = Joins {
            store,
            matches: &mut first,
            examined: &mut self.examined,
            limit: self.limit,
        };
        match Box::pin(joins.apply_to(known, definition, view)).await {
            Err(Stopped::Failed(error)) => Err(error),
            Ok(()) | Err(Stopped::Found) => {
                Ok(first.0.map(|bindings| definition.evidence(&bindings)))
            }
        }
    }
    /// Whether some negation of a rule is false for a match.
    async fn excludes<S>(
        &mut self,
        store: &mut S,
        view: &S::Snapshot,
        negations: &[Negation<T>],
        bindings: &Bindings<T>,
    ) -> Result<bool, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        for negation in negations {
            let found = self.find(store, view, &negation.atom, bindings).await?;
            if found.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn count<E>(&self, report: &mut RunReport) -> Result<(), ReasoningError<E>> {
        report.matches = report.matches.saturating_add(self.examined);
        if report.matches > self.limit.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        Ok(())
    }
}

/// Stages what follows from the matches whose negations are all true.
struct Negating<'a, S: ReasoningStore> {
    staging: &'a mut Staging,
    view: &'a S::Snapshot,
    search: Search<'a, S::Term>,
}
impl<S: ReasoningStore> Matches<S> for Negating<'_, S> {
    type Error = ReasoningError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        let search = &mut self.search;
        let excluded = search.excludes(store, self.view, &rule.negations, &bindings);
        if excluded.await? {
            return Ok(());
        }
        self.staging.found(store, rule, bindings).await
    }
}

/// Looks for a match that a rule used and that a new fact excludes.
struct Overturning<'a, S: ReasoningStore> {
    /// The rule, of which the matches have the first variables.
    rule: &'a Rule<S::Term>,
    /// How many premises of the joined rule belong to the negation.
    negated: usize,
    earlier: &'a S::Snapshot,
    search: Search<'a, S::Term>,
    found: Option<Vec<[S::Term; 3]>>,
}
impl<S: ReasoningStore> Matches<S> for Overturning<'_, S> {
    type Error = Stopped<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        joined: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        let (search, negations) = (&mut self.search, &self.rule.negations);
        let excluded = search.excludes(store, self.earlier, negations, &bindings);
        if excluded.await? {
            return Ok(());
        }
        let premises = joined.premises[..self.negated].iter();
        let facts = premises.filter(|atom| atom.relation == Relation::Triple);
        self.found = Some(facts.map(|atom| atom.ground(&bindings)).collect());
        Err(Stopped::Found)
    }
}

impl<P: TripleSource> Round<'_, P> {
    /// Apply a rule with negated premises, after a look whether the facts since the last
    /// round make an earlier use of it wrong.
    pub(super) async fn derive_negating<S>(
        &self,
        store: &mut S,
        (rule, definitions): (&Rule<P::Term>, &[Rule<P::Term>]),
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        self.find_overturned(store, (rule, definitions), limits, report)
            .await?;
        let mut negating = Negating {
            staging,
            view: self.view,
            search: Search {
                definitions,
                examined: 0,
                limit: limits.matches,
            },
        };
        let mut joins = Joins {
            store,
            matches: &mut negating,
            examined: &mut report.matches,
            limit: limits.matches,
        };
        self.apply(rule, &mut joins).await?;
        negating.search.count(report)
    }
    /// A use of the rule is wrong if its premises were all in the earlier view, its
    /// negations were true there, and one of them is false in this view.
    async fn find_overturned<S>(
        &self,
        store: &mut S,
        (rule, definitions): (&Rule<P::Term>, &[Rule<P::Term>]),
        limits: RunLimits,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let Some(earlier) = self.earlier else {
            return Ok(());
        };
        let watched = rule.negations.iter().filter(|n| n.watched.is_some());
        for negation in watched {
            let joined = rule.with_negated(negation, definitions);
            let negated = joined.premises.len() - rule.premises.len();
            let mut overturning = Overturning {
                rule,
                negated,
                earlier,
                search: Search {
                    definitions,
                    examined: 0,
                    limit: limits.matches,
                },
                found: None,
            };
            let mut joins = Joins {
                store,
                matches: &mut overturning,
                examined: &mut report.matches,
                limit: limits.matches,
            };
            let searched = self
                .apply_added(&joined, negated, earlier, &mut joins)
                .await;
            overturning.search.count(report)?;
            match (searched, overturning.found) {
                (Err(Stopped::Failed(error)), _) => return Err(error),
                (Ok(()), _) | (_, None) => {}
                (Err(Stopped::Found), Some(facts)) => {
                    let overturned = OverturnedNegation {
                        rule: rule.id,
                        part: OverturnedPart::Not,
                        facts: super::Premises::new(facts),
                    };
                    return Err(overturned.report(store).await);
                }
            }
        }
        Ok(())
    }
    /// Find the matches in which one of the first premises has a new fact, and all the
    /// others have earlier ones.
    async fn apply_added<S, M>(
        &self,
        joined: &Rule<P::Term>,
        negated: usize,
        earlier: &P,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<(), M::Error>
    where
        M: Matches<S>,
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        for (first, premise) in joined.premises[..negated].iter().enumerate() {
            if premise.relation == Relation::TripleTerm {
                // What a term consists of never changes.
                continue;
            }
            let probe = premise.probe(&joined.unbound());
            let added = self.view.scan_added(earlier, probe.clone()).await;
            let added = added.map_err(ReasoningError::Storage)?;
            // A view that cannot tell what is new gives all matches from its first premise.
            let is_known = added.is_some();
            let rows = match added {
                Some(rows) => rows,
                None => {
                    let rows = self.view.scan(probe).await;
                    rows.map_err(ReasoningError::Storage)?
                }
            };
            let relation = |premise| {
                if premise >= negated || (is_known && premise < first) {
                    earlier
                } else {
                    self.view
                }
            };
            joins.apply_from(first, rows, joined, relation).await?;
            if !is_known {
                return Ok(());
            }
        }
        Ok(())
    }
}
impl<T: Clone> OverturnedNegation<T> {
    /// Hand it to the store. The error ends the run.
    pub(super) async fn report<S>(self, store: &mut S) -> ReasoningError<S::Error>
    where
        S: ReasoningStore<Term = T>,
    {
        let rule = self.rule;
        match store.overturned(self).await {
            Ok(()) => ReasoningError::NegationOverturned { rule },
            Err(error) => ReasoningError::Storage(error),
        }
    }
}
impl<T: Clone> Rule<T> {
    /// A rule for the matches of this one that a negation of it excludes: first the premises
    /// of the negation, and then its own ones.
    fn with_negated(&self, negation: &Negation<T>, definitions: &[Self]) -> Self {
        let atom = &negation.atom;
        let (mut premises, variables) = match atom.relation {
            Relation::Triple => (vec![atom.clone()], self.variables),
            relation => {
                let definition = Self::definition(definitions, relation);
                let definition = definition.for_row(&atom.slots, self.variables);
                (definition.premises, definition.variables)
            }
        };
        premises.extend_from_slice(&self.premises);
        Self {
            premises,
            variables,
            calculations: Vec::new(),
            grouping: None,
            negations: Vec::new(),
            ..self.clone()
        }
    }
}
